import {
  LIMITS,
  type AddOptions,
  type ConflictPolicy,
  type DownloadSummary,
  type EngineInfo,
  type ErrorBody,
  type ErrorCode,
  type Priority,
  type ProbeResult,
  type Settings,
} from "@dlm/protocol";

import { EngineError, type EngineConnection } from "../bridge/engine";
import { strings } from "../strings";

// What the dialogs that add downloads ask of the engine, and how they read its answers
// (docs/phase-5b-plan.md, section 4.5). No component is needed for any of it.

/** Where the folder comes from that a dialog shows when it opens. */
export type FolderSource = "setting" | "proposal" | "none";

/** The folder a dialog shows when it opens, and where it has it from. */
export interface FolderShown {
  readonly folder: string;
  readonly source: FolderSource;
}

/**
 * The folder a dialog begins with: the one the settings name. Where they name none, the one
 * the system names for what its user downloads, as a proposal, which the dialog says it is; and
 * where the system names none either, no folder. A proposal is shown and never used unseen:
 * the request names the folder the dialog showed.
 */
export function folderShown(settings: Settings | null, info: EngineInfo | null): FolderShown {
  const ofTheSettings = settings?.engine?.download_folder;
  if (ofTheSettings !== undefined && ofTheSettings !== "") {
    return { folder: ofTheSettings, source: "setting" };
  }
  const proposed = info?.paths.downloads_dir;
  if (proposed !== undefined && proposed !== "") {
    return { folder: proposed, source: "proposal" };
  }
  return { folder: "", source: "none" };
}

/** Why the engine did not do what it was asked, in its own words. */
export interface Refused {
  readonly code: ErrorCode | "transport";
  readonly message: string;
}

function refusedOf(error: unknown): Refused {
  if (error instanceof EngineError) {
    return { code: error.code, message: error.message };
  }
  return { code: "transport", message: error instanceof Error ? error.message : String(error) };
}

/** What became of asking a server about a file. */
export type Probed =
  { readonly kind: "said"; readonly said: ProbeResult } | ({ readonly kind: "refused" } & Refused);

/** Asks the engine what the server says about the file at an address. Nothing is put on record. */
export async function probe(connection: EngineConnection, url: string): Promise<Probed> {
  try {
    return { kind: "said", said: await connection.call("downloads.probe", { url }) };
  } catch (error) {
    return { kind: "refused", ...refusedOf(error) };
  }
}

/** What became of adding one address. */
export type AddedOne =
  | { readonly kind: "added"; readonly row: DownloadSummary }
  /** A download on record has the address already: its number. Nothing was added. */
  | { readonly kind: "on_record"; readonly id: number }
  | ({ readonly kind: "refused" } & Refused);

/** Adds one address. The options go to the engine in this one request, and nowhere else. */
export async function addOne(
  connection: EngineConnection,
  url: string,
  options: AddOptions,
): Promise<AddedOne> {
  try {
    return { kind: "added", row: await connection.call("downloads.add", { url, options }) };
  } catch (error) {
    if (error instanceof EngineError && error.code === "conflict" && error.download !== undefined) {
      return { kind: "on_record", id: error.download };
    }
    return { kind: "refused", ...refusedOf(error) };
  }
}

/**
 * Addresses in the parts they are sent in: a thousand in a request. A last part of one address
 * takes one from the part before it: to the engine a request for one address is a request for
 * one file, for which the text of a checksum file is read differently than for several.
 */
export function partsOf(urls: readonly string[]): string[][] {
  const parts: string[][] = [];
  for (let from = 0; from < urls.length; from += LIMITS.many) {
    parts.push(urls.slice(from, from + LIMITS.many));
  }
  const last = parts.at(-1);
  const before = parts.at(-2);
  if (last !== undefined && before !== undefined && last.length === 1) {
    const moved = before.pop();
    if (moved !== undefined) {
      last.unshift(moved);
    }
  }
  return parts;
}

/** One address of a batch that was checked: whether it would be taken, and why not. */
export interface CheckedAddress {
  readonly url: string;
  /** Why the address would not be taken. `null`: it would be. */
  readonly error: ErrorBody | null;
}

/**
 * Checks many addresses, and adds none: the engine says of each whether it would take it. No
 * server is asked. Rejects with an {@link EngineError} where the engine refuses a request as a
 * whole.
 *
 * A check carries no user and no password: nothing is asked of a server for it, and they go
 * to the engine with the request that adds, and with no other.
 */
export async function checkMany(
  connection: EngineConnection,
  urls: readonly string[],
  options: AddOptions,
): Promise<CheckedAddress[]> {
  const checkedWith: AddOptions = { ...options };
  delete checkedWith.credentials;
  const checked: CheckedAddress[] = [];
  for (const part of partsOf(urls)) {
    const { items } = await connection.call("downloads.add_batch", {
      urls: part,
      options: checkedWith,
      check_only: true,
    });
    for (const [index, url] of part.entries()) {
      const item = items[index];
      checked.push({ url, error: item?.outcome === "refused" ? item.error : null });
    }
  }
  return checked;
}

/** What became of adding many addresses. */
export interface AddedMany {
  /** The downloads that were put on record, in the order of their addresses. */
  readonly added: readonly DownloadSummary[];
  /** The addresses the engine did not take, each with the reason. */
  readonly refused: readonly CheckedAddress[];
  /** Why the engine could not be asked on, where a request failed as a whole. */
  readonly failure: string | null;
  /** How many addresses were not asked for, after such a failure. */
  readonly notAsked: number;
}

/**
 * Adds many addresses, a thousand in a request. `onProgress` is told after each request how
 * many addresses have been asked for. A request that fails as a whole ends it: what was added
 * until then is added, and the rest is counted as not asked for.
 */
export async function addMany(
  connection: EngineConnection,
  urls: readonly string[],
  options: AddOptions,
  onProgress?: (asked: number) => void,
): Promise<AddedMany> {
  const added: DownloadSummary[] = [];
  const refused: CheckedAddress[] = [];
  let asked = 0;
  for (const part of partsOf(urls)) {
    let items;
    try {
      ({ items } = await connection.call("downloads.add_batch", { urls: part, options }));
    } catch (error) {
      return { added, refused, failure: refusedOf(error).message, notAsked: urls.length - asked };
    }
    for (const [index, url] of part.entries()) {
      const item = items[index];
      if (item?.outcome === "added") {
        added.push(item.download);
      } else if (item?.outcome === "refused") {
        refused.push({ url, error: item.error });
      }
    }
    asked += part.length;
    onProgress?.(asked);
  }
  return { added, refused, failure: null, notAsked: 0 };
}

/** What the fields of a dialog hold beside the address and the folder. */
export interface OptionValues {
  readonly fileName: string;
  readonly conflictPolicy: ConflictPolicy;
  readonly priority: Priority;
  /** The most connections, as it was typed. Nothing typed: as many as the mode allows. */
  readonly maxConnections: string;
  /** The size the download stops beyond, in mebibytes, as it was typed. Nothing typed: none. */
  readonly sizeCap: string;
  readonly referrer: string;
  readonly digest: string;
  readonly checksumText: string;
  readonly startPaused: boolean;
  /**
   * The limit on bytes a second of the download's own, as it was typed, and the unit it was
   * typed in (Phase 6, subphase 6F). Nothing typed: what its queue and the whole allow.
   */
  readonly speedLimit: string;
  readonly speedLimitUnit: number;
}

/** The fields as a dialog opens with them: nothing is asked for beyond the address. */
export const NO_OPTIONS: OptionValues = {
  fileName: "",
  conflictPolicy: "ask",
  priority: "normal",
  maxConnections: "",
  sizeCap: "",
  referrer: "",
  digest: "",
  checksumText: "",
  startPaused: false,
  speedLimit: "",
  speedLimitUnit: 1024,
};

/** What a dialog holds that goes into the options of a request. */
export interface Given {
  /** The folder the dialog shows. It is named in every request: nothing goes where nobody looked. */
  readonly folder: string;
  readonly values: OptionValues;
  readonly user: string;
  readonly password: string;
  /** The user said that an address which is on record is to be added once more. */
  readonly again: boolean;
  /** The queue that was chosen (Phase 6, subphase 6F). `null`: the default queue. */
  readonly queue?: number | null;
  /** The category that was chosen. `null`: the one the engine decides on, or none. */
  readonly category?: number | null;
}

const MEBIBYTE = 1024 * 1024;
const WHOLE_NUMBER = /^[0-9]+$/u;

/**
 * The options of a request, from what a dialog holds: what was left as it is, is left out, so
 * that the engine decides as it does for a request that says nothing. Or what is wrong with a
 * field, in words for the user, where the page can tell before the engine is asked.
 */
export function optionsOf(
  given: Given,
): { readonly options: AddOptions } | { readonly problem: string } {
  const { values } = given;
  const options: AddOptions = { folder: given.folder };

  const fileName = values.fileName.trim();
  if (fileName !== "") {
    options.file_name = fileName;
  }
  const digest = values.digest.trim();
  const checksumText = values.checksumText.trim();
  if (digest !== "" && checksumText !== "") {
    return { problem: strings.options.digestOrText };
  }
  if (digest !== "") {
    options.digest = digest;
  }
  if (checksumText !== "") {
    options.checksum_text = values.checksumText;
  }
  if (values.conflictPolicy !== "ask") {
    options.conflict_policy = values.conflictPolicy;
  }
  const referrer = values.referrer.trim();
  if (referrer !== "") {
    options.referrer = referrer;
  }
  const sizeCap = values.sizeCap.trim();
  if (sizeCap !== "") {
    const bytes = Number(sizeCap) * MEBIBYTE;
    if (!WHOLE_NUMBER.test(sizeCap) || bytes < MEBIBYTE || !Number.isSafeInteger(bytes)) {
      return { problem: strings.options.sizeCapWrong };
    }
    options.size_cap = bytes;
  }
  const maxConnections = values.maxConnections.trim();
  if (maxConnections !== "") {
    const connections = Number(maxConnections);
    if (
      !WHOLE_NUMBER.test(maxConnections) ||
      connections < 1 ||
      connections > LIMITS.connectionsPerDownload
    ) {
      return { problem: strings.options.connectionsWrong(String(LIMITS.connectionsPerDownload)) };
    }
    options.max_connections = connections;
  }
  if (values.priority !== "normal") {
    options.priority = values.priority;
  }
  if (given.user !== "" || given.password !== "") {
    options.credentials = { user: given.user, password: given.password };
  }
  if (values.startPaused) {
    options.start_paused = true;
  }
  if (given.again) {
    options.again = true;
  }
  const speedLimit = values.speedLimit.trim();
  if (speedLimit !== "") {
    const number = Number(speedLimit);
    if (!Number.isFinite(number) || number <= 0) {
      return { problem: strings.options.speedLimitWrong };
    }
    // Whole bytes; the engine says why not where it cannot take them.
    options.speed_limit = Math.round(number * values.speedLimitUnit);
  }
  if (given.queue !== undefined && given.queue !== null) {
    options.queue = given.queue;
  }
  if (given.category !== undefined && given.category !== null) {
    options.category = given.category;
  }
  return { options };
}
