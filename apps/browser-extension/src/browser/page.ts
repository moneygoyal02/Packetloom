/**
 * The one piece of the extension that runs in a page, and only at the user's click on an entry
 * of the menu, in the tab of that click (`activeTab` and `scripting`; docs/security.md, section
 * 7): it reads the addresses of the links of the page, or of those the selection touches, and
 * hands them back. It reads nothing else of the page and changes nothing in it.
 *
 * The browser carries this function into the page as its text, so it stands on nothing outside
 * itself: no import, no constant of the module.
 */
export function linksInPage(selectionOnly: boolean): string[] {
  // More links than this in one page are not read: an offer holds a thousand.
  const mostRead = 20_000;
  const selection = selectionOnly ? document.getSelection() : null;
  if (selectionOnly && (selection === null || selection.isCollapsed)) {
    return [];
  }
  const found: string[] = [];
  for (const anchor of document.querySelectorAll("a[href]")) {
    if (found.length >= mostRead) {
      break;
    }
    if (!(anchor instanceof HTMLAnchorElement)) {
      continue;
    }
    if (selection !== null && !selection.containsNode(anchor, true)) {
      continue;
    }
    found.push(anchor.href);
  }
  return found;
}
