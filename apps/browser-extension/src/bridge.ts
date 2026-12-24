import type { BrowserName } from "@dlm/protocol";

import type { BrowserApi } from "./browser/api";
import { readRules, type Rules } from "./rules";

/**
 * The messages to the bridge and its answers (docs/api.md, section 2). One message, one
 * answer: the browser starts the bridge for each message and ends it afterwards.
 *
 * A message is built here from values the extension has held to the bridge's limits, and an
 * answer is read here field by field: what the bridge says is taken as what it is only where it
 * has the shape it should have, and as no answer otherwise.
 */

/** The version of the messages. */
const VERSION = 1;

/**
 * How long the browser's download waits for the bridge's answer to a capture: after this the
 * download is the browser's, whatever comes later (docs/phase-7-plan.md, sections 4.8 and
 * 4.11). The same wait holds for the status, which is read beside a capture.
 */
export const CAPTURE_WAIT_MS = 1_500;

/**
 * How long an offer of links waits: nothing of the browser waits on it, and the bridge itself
 * gives the engine five seconds. An offer of media (Phase 8, subphase 8G) waits the same.
 */
export const LINKS_WAIT_MS = 6_000;

/** What became of one message. */
export type Asked =
  /** The bridge took the message, and this is what it says of it. */
  | { readonly kind: "answered"; readonly answer: Readonly<Record<string, unknown>> }
  /** The bridge refused the message itself. */
  | { readonly kind: "refused"; readonly reason: string }
  /** The browser could not start the bridge, or the bridge ended without an answer. */
  | { readonly kind: "unreachable" }
  /** No answer came within the wait. */
  | { readonly kind: "silent" };

/** The reasons the extension gives where the bridge gave none, in the bridge's own form. */
export const BRIDGE_UNREACHABLE = "bridge_unreachable";
export const NO_ANSWER_IN_TIME = "no_answer_in_time";
export const ANSWER_INVALID = "answer_invalid";

/** An id for one message: twelve hexadecimal digits of the browser's own random numbers. */
function newId(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(6));
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

function read(answer: unknown, id: string): Asked {
  if (typeof answer !== "object" || answer === null) {
    return { kind: "refused", reason: ANSWER_INVALID };
  }
  const fields = answer as Readonly<Record<string, unknown>>;
  // An answer is to this message or to none: one that names another message is no answer.
  if (fields.v !== VERSION || (fields.id !== undefined && fields.id !== id)) {
    return { kind: "refused", reason: ANSWER_INVALID };
  }
  if (fields.ok === true) {
    return { kind: "answered", answer: fields };
  }
  if (fields.ok === false) {
    return {
      kind: "refused",
      reason: typeof fields.reason === "string" ? fields.reason : ANSWER_INVALID,
    };
  }
  return { kind: "refused", reason: ANSWER_INVALID };
}

/**
 * Hands one message to the bridge and waits for its answer for at most `waitMs`. An answer
 * that comes later is nobody's: whoever asked has gone on without it.
 */
async function ask(
  api: BrowserApi,
  type: "status" | "capture" | "add_urls" | "offer_media",
  fields: object,
  waitMs: number,
): Promise<Asked> {
  const id = newId();
  let giveUp: ReturnType<typeof setTimeout> | undefined;
  const silent = new Promise<Asked>((resolve) => {
    giveUp = setTimeout(() => resolve({ kind: "silent" }), waitMs);
  });
  const answered = api.sendToBridge({ v: VERSION, id, type, ...fields }).then(
    (answer): Asked => read(answer, id),
    (): Asked => ({ kind: "unreachable" }),
  );
  try {
    return await Promise.race([answered, silent]);
  } finally {
    clearTimeout(giveUp);
  }
}

/** The reason of an answer that says no, or of there being none. */
function reasonOf(asked: Asked): string {
  switch (asked.kind) {
    case "answered":
      return typeof asked.answer.reason === "string" ? asked.answer.reason : ANSWER_INVALID;
    case "refused":
      return asked.reason;
    case "unreachable":
      return BRIDGE_UNREACHABLE;
    case "silent":
      return NO_ANSWER_IN_TIME;
  }
}

/** What the application says of itself. */
export interface StatusAnswer {
  /** Whether the browser could start the bridge and the bridge answered. */
  readonly reached: boolean;
  /** Whether the engine runs and answered the bridge. */
  readonly running: boolean;
  /** Whether capture is switched on in the application. */
  readonly enabled: boolean;
  readonly rules: Rules;
  /** Why not, where the application did not say its rules. */
  readonly reason?: string | undefined;
}

/** Asks whether capture is enabled in the application, and for the rules. */
export async function askStatus(api: BrowserApi, rulesUntilKnown: Rules): Promise<StatusAnswer> {
  const asked = await ask(api, "status", {}, CAPTURE_WAIT_MS);
  if (
    asked.kind === "answered" &&
    asked.answer.running === true &&
    typeof asked.answer.enabled === "boolean"
  ) {
    return {
      reached: true,
      running: true,
      enabled: asked.answer.enabled,
      rules: readRules(asked.answer.rules),
    };
  }
  return {
    reached: asked.kind === "answered",
    running: false,
    enabled: true,
    rules: rulesUntilKnown,
    reason: reasonOf(asked),
  };
}

/** One cookie of the browser's session, as the bridge takes it (docs/api.md, section 2.2). */
export interface CookieRecord {
  readonly name: string;
  readonly value: string;
  /** In lower case, without a leading or a trailing dot. */
  readonly domain: string;
  readonly host_only: boolean;
  readonly path: string;
  readonly secure: boolean;
}

/** One download as it is handed over: the `item` of a capture (docs/api.md, section 2.2). */
export interface CaptureItem {
  readonly url: string;
  readonly final_url?: string;
  readonly referrer?: string;
  readonly filename?: string;
  readonly mime?: string;
  readonly size?: number;
  readonly incognito: boolean;
  /** The browser's session, where the user granted the host (Phase 8, subphase 8B). */
  readonly cookies?: readonly CookieRecord[];
  readonly user_agent?: string;
}

export type CaptureOutcome =
  | { readonly accepted: true; readonly downloadId: number }
  | { readonly accepted: false; readonly reason: string };

/**
 * Hands one download to the application. `accepted: true` is said only for an answer that
 * says so and names the download, and that came within the wait.
 */
export async function askCapture(
  api: BrowserApi,
  browser: BrowserName,
  item: CaptureItem,
): Promise<CaptureOutcome> {
  const asked = await ask(api, "capture", { browser, item }, CAPTURE_WAIT_MS);
  if (asked.kind === "answered" && asked.answer.accepted === true) {
    const downloadId = asked.answer.download_id;
    return typeof downloadId === "number"
      ? { accepted: true, downloadId }
      : { accepted: false, reason: ANSWER_INVALID };
  }
  return { accepted: false, reason: reasonOf(asked) };
}

export type LinksOutcome =
  { readonly accepted: true } | { readonly accepted: false; readonly reason: string };

/**
 * Offers the media of a page to the application's window (Phase 8, subphase 8G): the page to
 * look up and the addresses of its media elements, and nothing else of the page (no title,
 * D150). Nothing of the session goes with it: the message is these fields and no other.
 */
export async function askMedia(
  api: BrowserApi,
  browser: BrowserName,
  page: string,
  urls: readonly string[],
): Promise<LinksOutcome> {
  const asked = await ask(api, "offer_media", { browser, page, urls }, LINKS_WAIT_MS);
  if (asked.kind === "answered" && asked.answer.accepted === true) {
    return { accepted: true };
  }
  return { accepted: false, reason: reasonOf(asked) };
}

/** Offers links to the application's window. */
export async function askLinks(
  api: BrowserApi,
  browser: BrowserName,
  urls: readonly string[],
  page: string | undefined,
): Promise<LinksOutcome> {
  const fields = page === undefined ? { browser, urls } : { browser, urls, page };
  const asked = await ask(api, "add_urls", fields, LINKS_WAIT_MS);
  if (asked.kind === "answered" && asked.answer.accepted === true) {
    return { accepted: true };
  }
  return { accepted: false, reason: reasonOf(asked) };
}
