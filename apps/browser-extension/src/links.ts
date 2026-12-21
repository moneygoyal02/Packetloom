import { askLinks } from "./bridge";
import type { BrowserApi, MenuClick, MenuEntry } from "./browser/api";
import { isAddress, MOST_LINKS } from "./limits";
import { PRODUCT_NAME } from "./names";
import { keepLastAnswer } from "./state";

/**
 * The entries of the browser's menu, and what a click on one does (docs/phase-7-plan.md,
 * section 4.8): the link under the pointer, the links the selection touches, or every link of
 * the page is offered to the application's window, where the user decides what becomes of
 * them (docs/roadmap.md, D118). Nothing is added to the downloads from here.
 */
export const LINK_MENU = "packetloom-link";
export const SELECTION_MENU = "packetloom-selection";
export const PAGE_MENU = "packetloom-page";

export const MENUS: readonly MenuEntry[] = [
  { id: LINK_MENU, title: `Download link with ${PRODUCT_NAME}`, context: "link" },
  {
    id: SELECTION_MENU,
    title: `Download selected links with ${PRODUCT_NAME}`,
    context: "selection",
  },
  { id: PAGE_MENU, title: `Download all links with ${PRODUCT_NAME}`, context: "page" },
];

/** The links of one offer, and how many more were found than one offer holds. */
export interface Prepared {
  readonly urls: readonly string[];
  readonly beyond: number;
}

/**
 * What of the links that were found is offered: the addresses the bridge takes, each once, in
 * the order in which they were found, and no more than one offer holds.
 */
export function prepareLinks(found: readonly string[]): Prepared {
  const urls = new Set<string>();
  let beyond = 0;
  for (const url of found) {
    if (!isAddress(url) || urls.has(url)) {
      continue;
    }
    if (urls.size >= MOST_LINKS) {
      beyond += 1;
    } else {
      urls.add(url);
    }
  }
  return { urls: [...urls], beyond };
}

/** A click on one of the three entries. Never rejects. */
export async function onMenu(api: BrowserApi, click: MenuClick): Promise<void> {
  try {
    await offer(api, click);
  } catch {
    // The user's click came to nothing, and the popup says so with the next answer.
  }
}

async function offer(api: BrowserApi, click: MenuClick): Promise<void> {
  let found: readonly string[];
  if (click.menuId === LINK_MENU) {
    found = click.linkUrl === undefined ? [] : [click.linkUrl];
  } else if (
    (click.menuId === SELECTION_MENU || click.menuId === PAGE_MENU) &&
    click.tabId !== undefined
  ) {
    found = await api.linksOfTab(click.tabId, click.menuId === SELECTION_MENU);
  } else {
    return;
  }
  const { urls, beyond } = prepareLinks(found);
  if (urls.length === 0) {
    await keepLastAnswer(api, { what: "links", outcome: "no_links" });
    return;
  }
  const page = isAddress(click.pageUrl) ? click.pageUrl : undefined;
  const outcome = await askLinks(api, api.name, urls, page);
  await keepLastAnswer(api, {
    what: "links",
    outcome: outcome.accepted ? "accepted" : outcome.reason,
    count: urls.length,
    beyond,
  });
}
