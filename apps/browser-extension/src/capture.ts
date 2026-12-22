import { askCapture, type CaptureItem } from "./bridge";
import type { BrowserApi, BrowserDownload, Decision } from "./browser/api";
import { fileNameOf, isAddress, mimeOf, sizeOf } from "./limits";
import { leftByRules, OPEN_RULES } from "./rules";
import { sessionFor, siteOf } from "./session";
import { isSwitchedOn, keepLastAnswer } from "./state";
import { freshStatus, readStatus } from "./status";

/**
 * The capture (docs/phase-7-plan.md, sections 4.8 and 4.11): a download that begins in the
 * browser is offered to the application, and the browser keeps it unless the application says,
 * within the wait, that it has taken it.
 *
 * Whatever goes wrong, the download is the browser's: the switch is off, the address is none the
 * bridge takes, the rules leave it to the browser, the bridge is not there, the application is
 * not running, it refuses, or it does not answer in time. The browser's own download is
 * cancelled and taken out of the browser's list in one case only, an answer `accepted: true`
 * that came in time for a download that is still under way.
 *
 * Where the user granted the host of the download, the browser's session goes with the message
 * (Phase 8, subphase 8B; `session.ts`): read at the moment of the capture, handed over once,
 * and kept nowhere.
 */

/**
 * The download as the bridge takes it, held to the bridge's limits, or `undefined` where its
 * address is none the bridge takes. A field beyond its limit is left out: the engine asks the
 * server for what it needs.
 */
export function itemOf(download: BrowserDownload): CaptureItem | undefined {
  if (!isAddress(download.url)) {
    return undefined;
  }
  const finalUrl =
    isAddress(download.finalUrl) && download.finalUrl !== download.url
      ? download.finalUrl
      : undefined;
  const referrer = isAddress(download.referrer) ? download.referrer : undefined;
  const filename = fileNameOf(download.filename);
  const mime = mimeOf(download.mime);
  const size = sizeOf(download.totalBytes, download.fileSize);
  return {
    url: download.url,
    ...(finalUrl === undefined ? {} : { final_url: finalUrl }),
    ...(referrer === undefined ? {} : { referrer }),
    ...(filename === undefined ? {} : { filename }),
    ...(mime === undefined ? {} : { mime }),
    ...(size === undefined ? {} : { size }),
    incognito: download.incognito,
  };
}

/** Decides one download of the browser. Never rejects: what fails leaves the download. */
export async function onDownload(api: BrowserApi, download: BrowserDownload): Promise<Decision> {
  try {
    return await decide(api, download);
  } catch {
    return "left";
  }
}

async function decide(api: BrowserApi, download: BrowserDownload): Promise<Decision> {
  if (!(await isSwitchedOn(api))) {
    return "left";
  }
  // A download the browser has finished already is the browser's; so is one of our own making.
  if (download.state !== undefined && download.state !== "in_progress") {
    return "left";
  }
  if (download.byExtensionId !== undefined && download.byExtensionId === api.ownId) {
    return "left";
  }
  const item = itemOf(download);
  if (item === undefined) {
    return "left";
  }

  // The rules, where the application said them within the last minute. Where it did not, it is
  // asked beside the capture, for the downloads that follow: this one does not wait for it,
  // and is judged by the application alone. A private window is left to the browser until the
  // rules are known to take one.
  const known = await freshStatus(api);
  if (known === undefined) {
    void readStatus(api).catch(() => undefined);
  }
  const rules = known?.rules ?? OPEN_RULES;
  if (known?.running === true && !known.enabled) {
    return "left";
  }
  if (item.incognito && !rules.privateWindows) {
    return "left";
  }
  if (leftByRules(rules, item) !== undefined) {
    return "left";
  }

  // The browser's session, where its host is granted: read now, sent once.
  const session = await sessionFor(api, item);
  const withSession: CaptureItem =
    session.cookies.length === 0 && session.userAgent === undefined
      ? item
      : {
          ...item,
          ...(session.cookies.length === 0 ? {} : { cookies: session.cookies }),
          ...(session.userAgent === undefined ? {} : { user_agent: session.userAgent }),
        };
  const site = siteOf(item.url);

  const outcome = await askCapture(api, api.name, withSession);
  await keepLastAnswer(api, {
    what: "capture",
    outcome: outcome.accepted ? "accepted" : outcome.reason,
    session: session.note,
    // The host alone, for the popup to offer a grant; nothing else of the address.
    ...(session.note === "not_granted" && site !== undefined
      ? { host: site.host, scheme: site.scheme }
      : {}),
  });
  if (!outcome.accepted) {
    return "left";
  }

  // Taken, and in time. The browser's own download goes, if it is still under way: one the
  // browser finished meanwhile is a file of the user's, and stays where it is with its entry.
  if ((await api.stateOfDownload(download.id)) !== "in_progress") {
    return "left";
  }
  try {
    await api.cancelDownload(download.id);
  } catch {
    return "left";
  }
  await api.eraseDownload(download.id).catch(() => undefined);
  return "taken";
}
