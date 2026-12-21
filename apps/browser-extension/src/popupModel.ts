import { BRIDGE_UNREACHABLE } from "./bridge";
import type { BrowserApi } from "./browser/api";
import { PRODUCT_NAME } from "./names";
import { isSwitchedOn, lastAnswer, setSwitch } from "./state";
import { readStatus, type StatusRead } from "./status";
import { lastInWords, whyNot } from "./words";

/**
 * What the popup shows (docs/phase-7-plan.md, section 4.8): whether the application can be
 * reached, the switch, and what became of the last message, in plain words. The application is
 * asked each time the popup is opened and each time the switch is moved.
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

/** The view of the popup, with the application asked now. */
export async function viewOf(api: BrowserApi): Promise<PopupView> {
  const [on, last, status] = await Promise.all([
    isSwitchedOn(api),
    lastAnswer(api),
    readStatus(api).catch(() => undefined),
  ]);
  return {
    application: applicationInWords(status),
    on,
    rules:
      status?.running === true && !status.enabled
        ? `Capture is switched off in the settings of ${PRODUCT_NAME}.`
        : undefined,
    last: last === undefined ? undefined : lastInWords(last),
  };
}

/** The user's word on the switch: kept, and the application asked again. */
export async function switchTo(api: BrowserApi, on: boolean): Promise<PopupView> {
  await setSwitch(api, on);
  return viewOf(api);
}
