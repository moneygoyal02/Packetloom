import type { BrowserApi } from "./browser/api";
import { readRules, type Rules } from "./rules";

/**
 * What the extension keeps, and where (docs/phase-7-plan.md, section 4.8). Three values, and
 * no history: no address, no name of a file and no page is ever kept.
 *
 * - The switch, in the storage that outlasts the browser: whether the downloads of this browser
 *   are handed to the application at all.
 * - The status last read from the application, and the outcome of the last message, in the
 *   storage that is emptied when the browser ends.
 */
const SWITCH = "capture";
const STATUS = "status";
const LAST = "last";

/** Whether the downloads of this browser are handed over. On until the user says otherwise. */
export async function isSwitchedOn(api: BrowserApi): Promise<boolean> {
  return (await api.kept.get(SWITCH)) !== false;
}

export async function setSwitch(api: BrowserApi, on: boolean): Promise<void> {
  await api.kept.set(SWITCH, on);
}

/** What the application said of itself when it was last asked. */
export interface KnownStatus {
  /** When it was asked, in milliseconds since 1970. */
  readonly at: number;
  readonly running: boolean;
  readonly enabled: boolean;
  readonly rules: Rules;
}

export async function knownStatus(api: BrowserApi): Promise<KnownStatus | undefined> {
  const kept = await api.forNow.get(STATUS);
  if (typeof kept !== "object" || kept === null) {
    return undefined;
  }
  const fields = kept as Readonly<Record<string, unknown>>;
  if (
    typeof fields.at !== "number" ||
    typeof fields.running !== "boolean" ||
    typeof fields.enabled !== "boolean"
  ) {
    return undefined;
  }
  return {
    at: fields.at,
    running: fields.running,
    enabled: fields.enabled,
    rules: readRules(fields.rules),
  };
}

export async function keepStatus(api: BrowserApi, status: KnownStatus): Promise<void> {
  // In the form of the wire, which `readRules` reads back.
  await api.forNow.set(STATUS, {
    at: status.at,
    running: status.running,
    enabled: status.enabled,
    rules: {
      file_types: status.rules.fileTypes,
      min_size: status.rules.minSize,
      excluded_sites: status.rules.excludedSites,
      private_windows: status.rules.privateWindows,
    },
  });
}

/**
 * What became of the last message that was sent for the user: a download handed over, links
 * offered, or the media of a page offered (Phase 8, subphase 8G). The outcome is `accepted` or
 * the reason, and nothing of what was sent but, for a download captured without the browser's
 * session, the host it was captured from, which the popup offers to grant (Phase 8, subphase
 * 8B): the name of the host, and no address.
 */
export interface LastAnswer {
  readonly what: "capture" | "links" | "media";
  readonly outcome: string;
  /** How many links, or how many addresses of media, were offered. */
  readonly count?: number | undefined;
  /** How many links more than one offer holds were found, and left out. */
  readonly beyond?: number | undefined;
  /** Where the browser's session went with a capture, or why not. */
  readonly session?: string | undefined;
  /** The host of a download captured without the session, with the scheme of its address. */
  readonly host?: string | undefined;
  readonly scheme?: string | undefined;
}

export async function lastAnswer(api: BrowserApi): Promise<LastAnswer | undefined> {
  const kept = await api.forNow.get(LAST);
  if (typeof kept !== "object" || kept === null) {
    return undefined;
  }
  const fields = kept as Readonly<Record<string, unknown>>;
  if (
    (fields.what !== "capture" && fields.what !== "links" && fields.what !== "media") ||
    typeof fields.outcome !== "string"
  ) {
    return undefined;
  }
  return {
    what: fields.what,
    outcome: fields.outcome,
    count: typeof fields.count === "number" ? fields.count : undefined,
    beyond: typeof fields.beyond === "number" ? fields.beyond : undefined,
    session: typeof fields.session === "string" ? fields.session : undefined,
    host: typeof fields.host === "string" ? fields.host : undefined,
    scheme: typeof fields.scheme === "string" ? fields.scheme : undefined,
  };
}

export async function keepLastAnswer(api: BrowserApi, last: LastAnswer): Promise<void> {
  await api.forNow.set(LAST, last);
}
