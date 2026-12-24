import type { BrowserName } from "@dlm/protocol";

import { HOST_NAME } from "../names";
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
} from "./api";
import { linksInPage } from "./page";

/**
 * The browser behind `BrowserApi`: the one module of the extension that calls the browser's own
 * APIs (the lint holds every other module to that). What it declares of those APIs is what it
 * calls, and no more; the browsers' own declarations are not a dependency of this project.
 *
 * Chrome, Edge and Brave answer these calls with promises under Manifest V3, and so does
 * Firefox; the calls are written once for all of them.
 */

interface Listeners<Handler> {
  addListener(handler: Handler): void;
}

interface RawDownload {
  readonly id: number;
  readonly url: string;
  readonly finalUrl?: string;
  readonly referrer?: string;
  readonly filename?: string;
  readonly mime?: string;
  readonly totalBytes?: number;
  readonly fileSize?: number;
  readonly incognito?: boolean;
  readonly state?: string;
  readonly byExtensionId?: string;
}

interface RawArea {
  get(key: string): Promise<Readonly<Record<string, unknown>>>;
  set(items: Readonly<Record<string, unknown>>): Promise<void>;
}

interface RawClick {
  readonly menuItemId: string | number;
  readonly linkUrl?: string;
  readonly pageUrl?: string;
}

interface RawCookie {
  readonly name: string;
  readonly value: string;
  readonly domain: string;
  readonly hostOnly: boolean;
  readonly path: string;
  readonly secure: boolean;
  readonly sameSite?: string;
}

interface RawPartitionKey {
  readonly topLevelSite?: string;
}

interface RawCookieStore {
  readonly id: string;
  readonly tabIds: readonly number[];
}

interface RawTab {
  readonly id?: number;
  readonly url?: string;
  readonly incognito?: boolean;
}

interface RawPermissions {
  readonly permissions?: readonly string[];
  readonly origins?: readonly string[];
}

interface Extensions {
  readonly runtime: {
    readonly id: string;
    sendNativeMessage(host: string, message: object): Promise<unknown>;
    readonly onInstalled: Listeners<() => void>;
  };
  readonly downloads: {
    /** Chrome, Edge and Brave: the moment the name of the file is determined. Not in Firefox. */
    readonly onDeterminingFilename?: Listeners<
      (download: RawDownload, suggest: () => void) => boolean
    >;
    readonly onCreated: Listeners<(download: RawDownload) => void>;
    cancel(id: number): Promise<void>;
    erase(query: { readonly id: number }): Promise<unknown>;
    search(query: { readonly id: number }): Promise<readonly RawDownload[]>;
  };
  readonly storage: {
    readonly local: RawArea;
    readonly session?: RawArea;
  };
  readonly contextMenus: {
    removeAll(): Promise<void>;
    create(entry: {
      readonly id: string;
      readonly title: string;
      readonly contexts: readonly string[];
    }): unknown;
    readonly onClicked: Listeners<(click: RawClick, tab?: { readonly id?: number }) => void>;
  };
  /**
   * Runs code of the extension's own in a tab: a function of this module, carried in as its
   * text, or a file of the package, named by its path in the package. Never text that was made
   * into code (the lint and `cargo xtask check-architecture` hold every call to these two forms).
   */
  readonly scripting: {
    executeScript(
      injection:
        | {
            readonly target: { readonly tabId: number };
            readonly func: (selectionOnly: boolean) => string[];
            readonly args: readonly [boolean];
          }
        | {
            readonly target: { readonly tabId: number };
            readonly files: readonly string[];
          },
    ): Promise<readonly { readonly result?: unknown }[]>;
  };
  /** The user's grants: the permission to read cookies, and the origins it holds for. */
  readonly permissions: {
    getAll(): Promise<RawPermissions>;
    request(asked: RawPermissions): Promise<boolean>;
    remove(given: RawPermissions): Promise<boolean>;
    contains(asked: RawPermissions): Promise<boolean>;
  };
  /**
   * The cookies, where the user granted the permission (Phase 8, subphase 8B). Absent until
   * then in some browsers; `getPartitionKey` in a Chromium browser of 132 or later alone.
   */
  readonly cookies?: {
    getAll(details: {
      readonly url: string;
      readonly storeId?: string;
      readonly partitionKey?: RawPartitionKey;
    }): Promise<readonly RawCookie[]>;
    getAllCookieStores(): Promise<readonly RawCookieStore[]>;
    readonly getPartitionKey?: (details: {
      readonly tabId: number;
    }) => Promise<{ readonly partitionKey?: RawPartitionKey }>;
  };
  readonly tabs: {
    query(query: {
      readonly active?: boolean;
      readonly lastFocusedWindow?: boolean;
    }): Promise<readonly RawTab[]>;
  };
}

function stateOf(state: string | undefined): DownloadState | undefined {
  return state === "in_progress" || state === "interrupted" || state === "complete"
    ? state
    : undefined;
}

function downloadOf(raw: RawDownload): BrowserDownload {
  return {
    id: raw.id,
    url: raw.url,
    finalUrl: raw.finalUrl,
    referrer: raw.referrer,
    filename: raw.filename,
    mime: raw.mime,
    totalBytes: raw.totalBytes,
    fileSize: raw.fileSize,
    incognito: raw.incognito === true,
    state: stateOf(raw.state),
    byExtensionId: raw.byExtensionId,
  };
}

function areaOf(raw: RawArea): StorageArea {
  return {
    get: async (key) => (await raw.get(key))[key],
    set: (key, value) => raw.set({ [key]: value }),
  };
}

/** A place for what is kept until the browser ends, in a browser that has no storage for it. */
function memory(): StorageArea {
  const values = new Map<string, unknown>();
  return {
    get: (key) => Promise.resolve(values.get(key)),
    set: (key, value) => {
      values.set(key, value);
      return Promise.resolve();
    },
  };
}

function cookieOf(raw: RawCookie): BrowserCookie {
  return {
    name: raw.name,
    value: raw.value,
    domain: raw.domain,
    hostOnly: raw.hostOnly,
    path: raw.path,
    secure: raw.secure,
    sameSite: raw.sameSite,
  };
}

/** The permission to read cookies, with these origins. */
function cookiesOn(origins: readonly string[]): RawPermissions {
  return { permissions: ["cookies"], origins };
}

/**
 * The session as the browser gives it (Phase 8, subphase 8B). The `cookies` namespace is read
 * when it is called, not when the extension starts: a browser that adds it with the grant is
 * then found with it.
 */
function sessionOf(extensions: Extensions): SessionApi {
  const { permissions, tabs } = extensions;
  const cookies = (): NonNullable<Extensions["cookies"]> | undefined => extensions.cookies;
  return {
    async grantedOrigins(): Promise<readonly string[]> {
      const held = await permissions.getAll();
      return held.permissions?.includes("cookies") === true ? (held.origins ?? []) : [];
    },
    request: (origins) => permissions.request(cookiesOn(origins)),
    async remove(origins, cookiesToo): Promise<void> {
      await permissions.remove(cookiesToo ? cookiesOn(origins) : { origins });
    },
    contains: (origin) => permissions.contains(cookiesOn([origin])),
    async cookiesFor(url, storeId, partitionKey): Promise<readonly BrowserCookie[]> {
      const api = cookies();
      if (api === undefined) {
        return [];
      }
      // The key is passed only where one was given, and never empty: an empty key would
      // answer with every partition.
      const found = await api.getAll({
        url,
        ...(storeId === undefined ? {} : { storeId }),
        ...(partitionKey?.topLevelSite === undefined
          ? {}
          : { partitionKey: { topLevelSite: partitionKey.topLevelSite } }),
      });
      return found.map(cookieOf);
    },
    async partitionKeyOf(tabId): Promise<PartitionKey | undefined> {
      const read = cookies()?.getPartitionKey;
      if (read === undefined || tabId < 0) {
        return undefined;
      }
      const answer = await read({ tabId });
      return answer.partitionKey === undefined
        ? undefined
        : { topLevelSite: answer.partitionKey.topLevelSite };
    },
    async privateStoreId(): Promise<string | undefined> {
      const api = cookies();
      if (api === undefined) {
        return undefined;
      }
      // The store whose tabs are private windows' alone. The tabs say whether they are
      // private without any permission; which store holds a tab, the stores say.
      const [stores, open] = await Promise.all([api.getAllCookieStores(), tabs.query({})]);
      const privateTabs = new Set(
        open.filter((tab) => tab.incognito === true && tab.id !== undefined).map((tab) => tab.id),
      );
      const found = stores.find(
        (store) => store.tabIds.length > 0 && store.tabIds.every((id) => privateTabs.has(id)),
      );
      return found?.id;
    },
    async activeTab(): Promise<ActiveTab | undefined> {
      const [tab] = await tabs.query({ active: true, lastFocusedWindow: true });
      return tab?.id === undefined
        ? undefined
        : { id: tab.id, url: tab.url, incognito: tab.incognito === true };
    },
    userAgent:
      (globalThis as { readonly navigator?: { readonly userAgent?: string } }).navigator
        ?.userAgent ?? "",
  };
}

/** The browser this package was built for; Brave loads the package of Chrome and says so. */
function nameOf(): BrowserName {
  if (__BROWSER__ !== "chrome") {
    return __BROWSER__;
  }
  const navigator = (globalThis as { readonly navigator?: { readonly brave?: unknown } }).navigator;
  return navigator?.brave === undefined ? "chrome" : "brave";
}

export function realBrowser(): BrowserApi {
  const globals = globalThis as { readonly browser?: Extensions; readonly chrome?: Extensions };
  const extensions = globals.browser ?? globals.chrome;
  if (extensions === undefined) {
    throw new Error("the extension runs in a browser, and this is none");
  }
  const { runtime, downloads, storage, contextMenus, scripting } = extensions;

  return {
    name: nameOf(),
    ownId: runtime.id,

    onDownload(handler: (download: BrowserDownload) => Promise<Decision>): void {
      const determining = downloads.onDeterminingFilename;
      if (determining === undefined) {
        downloads.onCreated.addListener((raw) => {
          void handler(downloadOf(raw));
        });
        return;
      }
      determining.addListener((raw, suggest) => {
        // The browser waits with the file until it is told to go on; it is told so unless
        // the download was taken, which cancelled it.
        void handler(downloadOf(raw)).then(
          (decision) => {
            if (decision === "left") {
              suggest();
            }
          },
          () => suggest(),
        );
        return true;
      });
    },

    sendToBridge: (message) => runtime.sendNativeMessage(HOST_NAME, message),
    cancelDownload: (id) => downloads.cancel(id),
    eraseDownload: async (id) => {
      await downloads.erase({ id });
    },
    stateOfDownload: async (id) => stateOf((await downloads.search({ id }))[0]?.state),

    kept: areaOf(storage.local),
    forNow: storage.session === undefined ? memory() : areaOf(storage.session),

    async setMenus(entries: readonly MenuEntry[]): Promise<void> {
      await contextMenus.removeAll();
      for (const entry of entries) {
        contextMenus.create({ id: entry.id, title: entry.title, contexts: [entry.context] });
      }
    },
    onMenu(handler: (click: MenuClick) => Promise<void>): void {
      contextMenus.onClicked.addListener((click, tab) => {
        void handler({
          menuId: String(click.menuItemId),
          linkUrl: click.linkUrl,
          pageUrl: click.pageUrl,
          tabId: tab?.id,
        });
      });
    },
    async linksOfTab(tabId: number, selectionOnly: boolean): Promise<readonly string[]> {
      const results = await scripting.executeScript({
        target: { tabId },
        func: linksInPage,
        args: [selectionOnly],
      });
      const found = results[0]?.result;
      return Array.isArray(found)
        ? found.filter((one): one is string => typeof one === "string")
        : [];
    },
    async mediaOfTab(tabId: number): Promise<FoundMedia> {
      // The one script of the package that runs in a page (Phase 8, subphase 8G): a file of
      // the package, `public/find-media.js`, which the browser answers with the value of its
      // last statement.
      const results = await scripting.executeScript({
        target: { tabId },
        files: ["find-media.js"],
      });
      const found = results[0]?.result;
      if (typeof found !== "object" || found === null) {
        return { urls: [] };
      }
      const fields = found as { readonly urls?: unknown };
      return {
        urls: Array.isArray(fields.urls)
          ? fields.urls.filter((one): one is string => typeof one === "string")
          : [],
      };
    },

    onInstalled: (handler) => runtime.onInstalled.addListener(handler),

    session: sessionOf(extensions),
  };
}
