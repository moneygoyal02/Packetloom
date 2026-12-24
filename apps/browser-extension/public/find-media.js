// @ts-check
/*
 * The one script of the package that runs in a page: at the user's click on "Find media on this
 * page" in the popup, in the tab of that click, which `activeTab` permits for that tab and that
 * click alone (Phase 8, subphase 8G; docs/phase-8-plan.md, section 4.10; docs/security.md,
 * section 7). It reads the addresses of the page's `video`, `audio` and `source` elements, and
 * hands them back as the value of its last statement, which is how a browser answers a script
 * it was given as a file. It reads nothing else of the page, not even its title (D150), and
 * changes nothing in it.
 *
 * The browser is given this file as it stands, outside the bundle: it stands on nothing outside
 * itself, imports nothing, and declares nothing at the top level, so that it runs in the same
 * page a second time.
 */
(() => {
  /** The most addresses an offer holds (docs/api.md, section 2.3). */
  const most = 100;
  /** The longest address, in units of the text here; the extension counts the bytes again. */
  const longest = 16 * 1024;
  /** @type {string[]} */
  const urls = [];
  for (const element of document.querySelectorAll("video, audio, source")) {
    if (urls.length >= most) {
      break;
    }
    // What the element plays now, where the browser has chosen a source; else what it names.
    // A `blob:` or `data:` address stays in the browser, and is not an address of the web.
    const address =
      element instanceof HTMLMediaElement
        ? element.currentSrc || element.src
        : element instanceof HTMLSourceElement
          ? element.src
          : "";
    if (!/^https?:\/\//iu.test(address) || address.length > longest || urls.includes(address)) {
      continue;
    }
    urls.push(address);
  }
  return { urls };
})();
