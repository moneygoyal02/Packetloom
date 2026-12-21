import type { BrowserName } from "@dlm/protocol";

import { HOST_NAME } from "../names";
import type {
  BrowserApi,
  BrowserDownload,
  Decision,
  DownloadState,
  MenuClick,
  MenuEntry,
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
  readonly scripting: {
    executeScript(injection: {
      readonly target: { readonly tabId: number };
      readonly func: (selectionOnly: boolean) => string[];
      readonly args: readonly [boolean];
    }): Promise<readonly { readonly result?: unknown }[]>;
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

    onInstalled: (handler) => runtime.onInstalled.addListener(handler),
  };
}
