import type { BrowserApi } from "./browser/api";
import { onDownload } from "./capture";
import { MENUS, onMenu } from "./links";

/**
 * Everything the extension does in the background, said to the browser in one place: the
 * entries of the menu when it is installed, the capture when a download begins, the offer of
 * links when an entry is clicked. Called once, at once, each time the browser starts the
 * background script: a browser that stops the script between two events finds the listeners
 * again only if they are named before anything is waited for.
 */
export function start(api: BrowserApi): void {
  api.onInstalled(() => {
    void api.setMenus(MENUS).catch(() => undefined);
  });
  api.onDownload((download) => onDownload(api, download));
  api.onMenu((click) => onMenu(api, click));
}
