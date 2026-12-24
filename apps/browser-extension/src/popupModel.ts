import { BRIDGE_UNREACHABLE } from "./bridge";
import type { BrowserApi } from "./browser/api";
import { findMedia as offerTheMedia, isExcludedHost } from "./media";
import { PRODUCT_NAME } from "./names";
import { patternsFor, siteOf } from "./session";
import { isSwitchedOn, lastAnswer, setSwitch } from "./state";
import { readStatus, type StatusRead } from "./status";
import { lastInWords, whyNot } from "./words";

/**
 * What the popup shows (docs/phase-7-plan.md, section 4.8): whether the application can be
 * reached, the switch, and what became of the last message, in plain words. The application is
 * asked each time the popup is opened and each time the switch is moved.
 *
 * And since Phase 8 (subphase 8B; docs/phase-8-plan.md, section 4.1) the browser's session: the
 * host of the tab the user is looking at, with the offer to use the session on it; the hosts
 * granted so far, each with the offer to forget it; and the host of a download that was captured
 * without the session, with the offer to grant it for the next time. The browser's own record
 * of grants is the only record.
 *
 * And since subphase 8G "Find media on this page", offered for a page of the web whose host
 * is not on the list of `media.ts`, where the popup says that it is not available instead.
 */
export interface PopupView {
  /** Whether the application can take downloads, in a sentence or two. */
  readonly application: string;
  /** Whether the downloads of this browser are handed over. */
  readonly on: boolean;
  /** What the application's own settings say of capture, where they keep it from happening. */
  readonly rules: string | undefined;
  /** What became of the last download or the last links. */
  readonly last: string | undefined;
  /** The browser's session: what can be granted, and what is. */
  readonly session: SessionView;
  /** "Find media on this page": whether it is offered for the tab, and what is said instead. */
  readonly media: MediaView;
}

export interface MediaView {
  /** Whether the action is offered: the tab shows a page of the web, of a host not listed. */
  readonly offered: boolean;
  /** What is said in its place, where the host is one the action is not offered on. */
  readonly note: string | undefined;
}

export interface SessionView {
  /** The host of the tab the user is looking at, where the browser says it. */
  readonly tab: Site | undefined;
  /** Whether that host is granted already. */
  readonly tabGranted: boolean;
  /** The origins granted, as the browser lists them. */
  readonly granted: readonly string[];
  /** The host of the last download captured without the session, where there was one. */
  readonly without: Site | undefined;
}

export interface Site {
  readonly scheme: string;
  readonly host: string;
}

const STAYS = "Downloads stay with the browser.";

function applicationInWords(status: StatusRead | undefined): string {
  if (status?.running === true) {
    return `${PRODUCT_NAME} is running.`;
  }
  const reason = status?.reason;
  if (reason === undefined || reason === "app_not_running") {
    return `${PRODUCT_NAME} is not running. ${STAYS}`;
  }
  if (reason === BRIDGE_UNREACHABLE) {
    return `This browser is not connected to ${PRODUCT_NAME}: open ${PRODUCT_NAME}, then Settings, then Browsers. ${STAYS}`;
  }
  return `${PRODUCT_NAME} cannot take downloads now, because ${whyNot(reason)}. ${STAYS}`;
}

/** Whether a pattern of the browser's record covers this host under this scheme. */
function covers(pattern: string, site: Site): boolean {
  const found = /^([a-z]+):\/\/(\*\.)?([^/]+)\/\*$/u.exec(pattern);
  if (found === null) {
    return false;
  }
  const [, scheme, wildcard, host] = found;
  if (scheme !== site.scheme && scheme !== "*") {
    return false;
  }
  if (host === "*") {
    return true;
  }
  return host === site.host || (wildcard !== undefined && site.host.endsWith(`.${host}`));
}

async function sessionView(api: BrowserApi): Promise<SessionView> {
  const [granted, tab, last] = await Promise.all([
    api.session.grantedOrigins().catch((): readonly string[] => []),
    api.session.activeTab().catch(() => undefined),
    lastAnswer(api),
  ]);
  const site = tab?.url === undefined ? undefined : siteOf(tab.url);
  const tabSite =
    site !== undefined && (site.scheme === "http" || site.scheme === "https") ? site : undefined;
  const without =
    last?.what === "capture" && last.session === "not_granted" && last.host !== undefined
      ? { scheme: last.scheme ?? "https", host: last.host }
      : undefined;
  return {
    tab: tabSite,
    tabGranted: tabSite !== undefined && granted.some((pattern) => covers(pattern, tabSite)),
    granted,
    without:
      without !== undefined && !granted.some((pattern) => covers(pattern, without))
        ? without
        : undefined,
  };
}

/** What "Find media on this page" is for the tab the session view read. */
function mediaView(session: SessionView): MediaView {
  if (session.tab === undefined) {
    return { offered: false, note: undefined };
  }
  return isExcludedHost(session.tab.host)
    ? { offered: false, note: "Finding media is not available on this site." }
    : { offered: true, note: undefined };
}

/** The view of the popup, with the application asked now. */
export async function viewOf(api: BrowserApi): Promise<PopupView> {
  const [on, last, status, session] = await Promise.all([
    isSwitchedOn(api),
    lastAnswer(api),
    readStatus(api).catch(() => undefined),
    sessionView(api),
  ]);
  return {
    application: applicationInWords(status),
    on,
    rules:
      status?.running === true && !status.enabled
        ? `Capture is switched off in the settings of ${PRODUCT_NAME}.`
        : undefined,
    last: last === undefined ? undefined : lastInWords(last),
    session,
    media: mediaView(session),
  };
}

/**
 * The user asks for the media of the page: the page is read and offered (`media.ts`), and
 * what became of it is in the view. Never rejects.
 */
export async function findMedia(api: BrowserApi): Promise<PopupView> {
  await offerTheMedia(api).catch(() => undefined);
  return viewOf(api);
}

/** The user's word on the switch: kept, and the application asked again. */
export async function switchTo(api: BrowserApi, on: boolean): Promise<PopupView> {
  await setSwitch(api, on);
  return viewOf(api);
}

/**
 * The user asks for the session on a host: the browser is asked in the handler of the click,
 * before anything else, since it grants nothing outside one; it shows its own prompt. What the
 * browser says afterwards is the view.
 */
export function grant(api: BrowserApi, site: Site, subdomains: boolean): Promise<PopupView> {
  const asked = api.session.request(patternsFor(site.scheme, site.host, subdomains));
  return asked.catch(() => false).then(() => viewOf(api));
}

/** The user forgets a grant: its origins go, and the permission with the last of them. */
export async function forget(api: BrowserApi, origin: string): Promise<PopupView> {
  const granted = await api.session.grantedOrigins();
  const rest = granted.filter((pattern) => pattern !== origin);
  await api.session.remove([origin], rest.length === 0).catch(() => undefined);
  return viewOf(api);
}
