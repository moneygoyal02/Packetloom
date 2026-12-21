import { askStatus } from "./bridge";
import type { BrowserApi } from "./browser/api";
import { OPEN_RULES } from "./rules";
import { keepStatus, knownStatus, type KnownStatus } from "./state";

/**
 * The status of the application, read through the bridge at most once a minute
 * (docs/phase-7-plan.md, section 4.8) and whenever the popup is opened or its switch is moved:
 * whether capture is on there, and the rules.
 */

/** How long what the application said of itself is taken as it was said. */
export const STATUS_AGE_MS = 60_000;

/** What the application said within the last minute, or `undefined` where nothing is known. */
export async function freshStatus(api: BrowserApi): Promise<KnownStatus | undefined> {
  const known = await knownStatus(api);
  if (known === undefined) {
    return undefined;
  }
  const age = Date.now() - known.at;
  return age >= 0 && age < STATUS_AGE_MS ? known : undefined;
}

/** What a reading came to: the status that is kept, and why the application said nothing. */
export interface StatusRead extends KnownStatus {
  /** Why not, where the application did not say its rules: a reason of the bridge's. */
  readonly reason: string | undefined;
}

// One reading at a time for one browser: downloads that begin together ask once.
const reading = new WeakMap<BrowserApi, Promise<StatusRead>>();

/**
 * Asks the application now, and keeps what it says. Where it says nothing, what is kept is
 * that nothing runs, with the rules that leave a private window to the browser: a download is
 * then offered as any other, and the application's answer decides.
 */
export function readStatus(api: BrowserApi): Promise<StatusRead> {
  const underWay = reading.get(api);
  if (underWay !== undefined) {
    return underWay;
  }
  const read = (async (): Promise<StatusRead> => {
    const answer = await askStatus(api, OPEN_RULES);
    const status: KnownStatus = {
      at: Date.now(),
      running: answer.running,
      enabled: answer.enabled,
      rules: answer.rules,
    };
    await keepStatus(api, status);
    return { ...status, reason: answer.reason };
  })().finally(() => {
    reading.delete(api);
  });
  reading.set(api, read);
  return read;
}
