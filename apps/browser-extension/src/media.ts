import { askMedia } from "./bridge";
import type { BrowserApi } from "./browser/api";
import { isAddress, MEDIA_URLS_MOST } from "./limits";
import { siteOf } from "./session";
import { keepLastAnswer } from "./state";

/**
 * "Find media on this page" (Phase 8, subphase 8G; docs/phase-8-plan.md, section 4.10;
 * docs/roadmap.md, Decision H): at the user's click in the popup, the one script of the package
 * runs once in the tab the user is looking at, which `activeTab` permits for that tab and that
 * click, reads the addresses of its `video`, `audio` and `source` elements, and the page is
 * offered to the application with them, where the window opens its Media dialog: the page to
 * look up, the addresses to add as plain downloads. Nothing is added by this, nothing of the
 * browser's session goes with it, and nothing else of the page is read, not even its title
 * (D150): the offer is of addresses alone.
 *
 * On the hosts of the list below the action is not offered, in every package alike
 * (Decision H): the stores' rules name the downloading of YouTube videos, and one list is
 * simpler to hold and to explain than two. A host is on the list when it is a listed name or
 * ends with a dot and a listed name, read in lower case without a trailing dot.
 */
export const EXCLUDED_HOSTS: readonly string[] = [
  "youtube.com",
  "youtu.be",
  "youtube-nocookie.com",
  "googlevideo.com",
];

/** Whether the action is kept from a host: a listed name, or a name below one. */
export function isExcludedHost(host: string): boolean {
  const name = host.toLowerCase().replace(/\.+$/u, "");
  return EXCLUDED_HOSTS.some((listed) => name === listed || name.endsWith(`.${listed}`));
}

/** The reasons of the action's own, in the form of the bridge's reasons (`words.ts`). */
export const NO_PAGE = "no_page";
export const NOT_AVAILABLE_HERE = "not_available_here";
export const PAGE_NOT_READ = "page_not_read";

/**
 * What of the addresses the script found is offered: those the bridge takes, each once, in
 * the order of the page, and no more than one offer holds.
 */
export function prepareMedia(found: readonly string[]): readonly string[] {
  const urls = new Set<string>();
  for (const url of found) {
    if (urls.size >= MEDIA_URLS_MOST) {
      break;
    }
    if (isAddress(url)) {
      urls.add(url);
    }
  }
  return [...urls];
}

/** The site of a tab, where the tab shows a page of the web: nothing on a page of the browser. */
export function pageOf(
  url: string | undefined,
): { readonly host: string; readonly url: string } | undefined {
  if (!isAddress(url)) {
    return undefined;
  }
  const site = siteOf(url);
  return site === undefined || (site.scheme !== "http" && site.scheme !== "https")
    ? undefined
    : { host: site.host, url };
}

/** The user clicked "Find media on this page". What became of it is kept for the popup. */
export async function findMedia(api: BrowserApi): Promise<void> {
  const tab = await api.session.activeTab().catch(() => undefined);
  const page = pageOf(tab?.url);
  if (tab === undefined || page === undefined) {
    await keepLastAnswer(api, { what: "media", outcome: NO_PAGE });
    return;
  }
  if (isExcludedHost(page.host)) {
    await keepLastAnswer(api, { what: "media", outcome: NOT_AVAILABLE_HERE });
    return;
  }
  const found = await api.mediaOfTab(tab.id).catch(() => undefined);
  if (found === undefined) {
    await keepLastAnswer(api, { what: "media", outcome: PAGE_NOT_READ });
    return;
  }
  const urls = prepareMedia(found.urls);
  const outcome = await askMedia(api, api.name, page.url, urls);
  await keepLastAnswer(api, {
    what: "media",
    outcome: outcome.accepted ? "accepted" : outcome.reason,
    count: urls.length,
  });
}
