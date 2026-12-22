import type { CaptureItem, CookieRecord } from "./bridge";
import type { BrowserApi, BrowserCookie } from "./browser/api";
import {
  bytesOf,
  COOKIE_HEADER_BYTES,
  COOKIE_NAME_BYTES,
  COOKIE_PATH_BYTES,
  COOKIE_VALUE_BYTES,
  COOKIES_MOST,
  USER_AGENT_BYTES,
} from "./limits";

/**
 * The browser's session for a capture (docs/phase-8-plan.md, sections 2.2 and 4.1): where the
 * user granted the host of a download, the cookies the browser would send to its address are
 * read at the moment of the capture, held to the bridge's limits, and handed over in the one
 * message with the browser's user agent. Nothing of them is kept: not in the extension's
 * storage, not in a variable that outlives the message.
 *
 * What is read is what the browser answers for the address (domain, path, expiry and the secure
 * attribute are the browser's to judge), and then held to the SameSite rule of a download a
 * link starts: a top-level request of the page's own making, to which `lax`, `none` and
 * Chromium's `unspecified` go, and `strict` only where the page and the download are of one
 * site. Cookies partitioned under the page's site (CHIPS) are added where the browser can name
 * the partition of the page's tab, and never the cookies of every partition.
 */

/** Where the session went: with the message, or why not. */
export type SessionNote =
  /** The records went with the message. */
  | "sent"
  /** More cookies than the message holds: the first 200 went, by the browser's order. */
  | "trimmed"
  /** The cookies make a header beyond the limit: the capture went without the session. */
  | "too_large"
  /** The host is not granted: the capture went without the session. */
  | "not_granted"
  /** The download is of a private window, and the browser names no store for those. */
  | "no_private_store";

export interface SessionRead {
  readonly note: SessionNote;
  readonly cookies: readonly CookieRecord[];
  readonly userAgent: string | undefined;
}

/** The scheme and the host of an address, or `undefined` for an address that has neither. */
export function siteOf(
  url: string,
): { readonly scheme: string; readonly host: string } | undefined {
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return undefined;
  }
  const scheme = parsed.protocol.replace(/:$/u, "");
  const host = parsed.hostname.toLowerCase().replace(/\.$/u, "");
  return host === "" ? undefined : { scheme, host };
}

/**
 * The patterns a grant for a host is asked with: the host under its scheme, and under both
 * schemes for a page over plain HTTP, whose downloads may be either; widened to `*.` and the
 * host, which a browser reads as the host and every host below it, when its subdomains are to
 * be covered too (docs/phase-8-plan.md, section 2.2, point 2).
 */
export function patternsFor(scheme: string, host: string, subdomains: boolean): readonly string[] {
  const schemes = scheme === "http" ? ["http", "https"] : [scheme];
  const name = subdomains ? `*.${host}` : host;
  return schemes.map((one) => `${one}://${name}/*`);
}

/** The pattern of one address's origin: its scheme and host, every path. */
export function originPatternOf(url: string): string | undefined {
  const site = siteOf(url);
  return site === undefined ? undefined : `${site.scheme}://${site.host}/*`;
}

/** Whether two hosts are one site for a `strict` cookie: equal, or one below the other. */
export function sameSiteHosts(one: string, other: string): boolean {
  return one === other || one.endsWith(`.${other}`) || other.endsWith(`.${one}`);
}

/** Whether a cookie goes with a download a link started, by its SameSite attribute. */
export function goesWithADownload(
  cookie: BrowserCookie,
  downloadHost: string,
  pageHost: string | undefined,
): boolean {
  switch (cookie.sameSite) {
    case "strict":
      return pageHost !== undefined && sameSiteHosts(pageHost, downloadHost);
    case "lax":
    case "no_restriction":
    case "unspecified":
    case undefined:
      return true;
    default:
      return false;
  }
}

// The characters of a cookie's name and value as the bridge takes them (docs/api.md, section
// 2.3): printable ASCII, a space in the value, and no semicolon.
const NOT_A_NAME = /[^\x21-\x7e]|[;=,]/u;
const NOT_A_VALUE = /[^\x20-\x7e]|;/u;

/** The domain of a record: in lower case, without the leading dot the browser writes. */
function domainOf(cookie: BrowserCookie): string {
  return cookie.domain
    .toLowerCase()
    .replace(/^\.+/u, "")
    .replace(/\.+$/u, "")
    .replace(/^\[|\]$/gu, "");
}

/** One cookie as a record of the message, or `undefined` for one the bridge would refuse. */
export function recordOf(cookie: BrowserCookie): CookieRecord | undefined {
  const domain = domainOf(cookie);
  if (
    cookie.name === "" ||
    NOT_A_NAME.test(cookie.name) ||
    NOT_A_VALUE.test(cookie.value) ||
    bytesOf(cookie.name) > COOKIE_NAME_BYTES ||
    bytesOf(cookie.value) > COOKIE_VALUE_BYTES ||
    domain === "" ||
    domain.includes("..") ||
    !cookie.path.startsWith("/") ||
    NOT_A_VALUE.test(cookie.path) ||
    bytesOf(cookie.path) > COOKIE_PATH_BYTES
  ) {
    return undefined;
  }
  return {
    name: cookie.name,
    value: cookie.value,
    domain,
    host_only: cookie.hostOnly,
    path: cookie.path,
    secure: cookie.secure,
  };
}

/** Whether two cookies are one, by what tells them apart in a browser's jar. */
function same(one: BrowserCookie, other: BrowserCookie): boolean {
  return (
    one.name === other.name &&
    one.domain === other.domain &&
    one.path === other.path &&
    one.hostOnly === other.hostOnly
  );
}

/** The user agent as the bridge takes it: printable ASCII, at most 1 KiB; else none. */
export function userAgentOf(agent: string): string | undefined {
  return agent !== "" && /^[\x20-\x7e]+$/u.test(agent) && bytesOf(agent) <= USER_AGENT_BYTES
    ? agent
    : undefined;
}

/**
 * Reads the session for the download of `item`, where its host is granted: the cookies of its
 * address, and of the page's partition where the browser names one, held to the rules above and
 * to the limits of the bridge. Nothing is read for a host without a grant.
 */
export async function sessionFor(api: BrowserApi, item: CaptureItem): Promise<SessionRead> {
  const site = siteOf(item.url);
  const without = (note: SessionNote): SessionRead => ({ note, cookies: [], userAgent: undefined });
  if (site === undefined || !(await api.session.contains(`${site.scheme}://${site.host}/*`))) {
    return without("not_granted");
  }
  // The store: the browser's own for an ordinary window; the private windows' for a private
  // one, and none at all where the browser names no such store.
  let storeId: string | undefined;
  if (item.incognito) {
    storeId = await api.session.privateStoreId();
    if (storeId === undefined) {
      return without("no_private_store");
    }
  }
  const pageHost = item.referrer === undefined ? undefined : siteOf(item.referrer)?.host;

  // The cookies of the address, and those partitioned under the page's site where the tab the
  // user is in shows that page: the browser names the partition of a tab, and the download
  // names no tab of its own.
  const found = [...(await api.session.cookiesFor(item.url, storeId))];
  const tab = await api.session.activeTab();
  if (
    tab !== undefined &&
    tab.id >= 0 &&
    tab.incognito === item.incognito &&
    pageHost !== undefined &&
    tab.url !== undefined &&
    siteOf(tab.url)?.host === pageHost
  ) {
    const key = await api.session.partitionKeyOf(tab.id);
    if (key?.topLevelSite !== undefined) {
      for (const cookie of await api.session.cookiesFor(item.url, storeId, key)) {
        if (!found.some((seen) => same(seen, cookie))) {
          found.push(cookie);
        }
      }
    }
  }

  const records: CookieRecord[] = [];
  for (const cookie of found) {
    if (!goesWithADownload(cookie, site.host, pageHost)) {
      continue;
    }
    const record = recordOf(cookie);
    if (record !== undefined) {
      records.push(record);
    }
  }
  let note: SessionNote = "sent";
  if (records.length > COOKIES_MOST) {
    records.length = COOKIES_MOST;
    note = "trimmed";
  }
  const header = records.reduce(
    (sum, record) => sum + bytesOf(record.name) + 1 + bytesOf(record.value) + 2,
    0,
  );
  if (header > COOKIE_HEADER_BYTES) {
    return without("too_large");
  }
  return { note, cookies: records, userAgent: userAgentOf(api.session.userAgent) };
}
