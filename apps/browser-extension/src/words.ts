import { ANSWER_INVALID, BRIDGE_UNREACHABLE, NO_ANSWER_IN_TIME } from "./bridge";
import { PRODUCT_NAME } from "./names";
import type { LastAnswer } from "./state";

/**
 * The reasons of the bridge and of the engine in plain words, for the popup
 * (docs/api.md, sections 1.19 and 2.2). A reason this build does not know is said as itself:
 * the vocabulary may grow, and a word nobody translated is better than none.
 */
const WHY_NOT: Readonly<Record<string, string>> = {
  app_not_running: `${PRODUCT_NAME} is not running`,
  engine_refused: `${PRODUCT_NAME} refused it`,
  no_answer: `${PRODUCT_NAME} did not answer in time`,
  [NO_ANSWER_IN_TIME]: `${PRODUCT_NAME} did not answer in time`,
  [BRIDGE_UNREACHABLE]: `this browser is not connected to ${PRODUCT_NAME}`,
  [ANSWER_INVALID]: `${PRODUCT_NAME} gave an answer that could not be read`,
  capture_disabled: `capture is switched off in ${PRODUCT_NAME}`,
  private_window: "it came from a private window",
  excluded_by_rules: `the rules set in ${PRODUCT_NAME} leave it to the browser`,
  // Since the engine answers a capture by its own first request (docs/api.md, section 1.19),
  // this is also the word for a server that did not give the engine what it gave the browser.
  address_refused: `${PRODUCT_NAME} could not get the file itself, or does not take that address`,
  already_on_record: `${PRODUCT_NAME} has that download already`,
  no_window: `the window of ${PRODUCT_NAME} is not open`,
  caller_refused: `this extension is not one ${PRODUCT_NAME} was built for`,
  message_invalid: `${PRODUCT_NAME} could not read the message`,
  message_too_large: "the message was too large",
  url_invalid: "an address in it was not one that can be downloaded",
  name_invalid: "the name of the file was not one that can be used",
  too_many_urls: "there were too many links",
  test_run_invalid: "the bridge is set up for a test, and wrongly",
  // The reasons of "Find media on this page" (Phase 8, subphase 8G), the extension's own.
  no_page: "no page of a site is open in this tab",
  not_available_here: "finding media is not available on this site",
  page_not_read: "the page could not be read",
};

/** Why not, in words that end a sentence begun with "because". */
export function whyNot(reason: string): string {
  return WHY_NOT[reason] ?? `of "${reason}"`;
}

function links(count: number): string {
  return count === 1 ? "1 link" : `${count} links`;
}

function mediaAddresses(count: number): string {
  return count === 1 ? "1 address of media" : `${count} addresses of media`;
}

/** What became of the last download, the last links or the last page, as one sentence or two. */
export function lastInWords(last: LastAnswer): string {
  if (last.what === "capture") {
    return last.outcome === "accepted"
      ? `The last download was handed to ${PRODUCT_NAME}.`
      : `The last download stayed with the browser, because ${whyNot(last.outcome)}.`;
  }
  if (last.what === "media") {
    if (last.outcome !== "accepted") {
      return `The page was not offered, because ${whyNot(last.outcome)}.`;
    }
    const count = last.count ?? 0;
    return count === 0
      ? `The page was offered to ${PRODUCT_NAME}; no address of media was found on it.`
      : `The page was offered to ${PRODUCT_NAME} with ${mediaAddresses(count)}.`;
  }
  if (last.outcome === "no_links") {
    return "No link that can be downloaded was found there.";
  }
  if (last.outcome !== "accepted") {
    return `The links were not offered, because ${whyNot(last.outcome)}.`;
  }
  const count = last.count ?? 0;
  const offered = `${links(count)} ${count === 1 ? "was" : "were"} offered to ${PRODUCT_NAME}.`;
  return last.beyond !== undefined && last.beyond > 0
    ? `${offered} ${links(last.beyond)} more than one offer holds ${last.beyond === 1 ? "was" : "were"} left out.`
    : offered;
}
