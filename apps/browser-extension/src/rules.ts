import type { BrowserRules } from "@dlm/protocol";

/**
 * The rules of capture the user set in the application (docs/api.md, section 1.19), as the
 * extension applies them before it asks: a download the rules leave to the browser is not
 * handed over at all. The engine applies the same rules to whatever it is asked, so a rule the
 * extension read a moment too early changes nothing but one message.
 */
export interface Rules {
  /** The endings of the names that are captured, in lower case. None: every kind. */
  readonly fileTypes: readonly string[];
  /** The least size that is captured, where the browser knows the size. */
  readonly minSize: number | undefined;
  /** The sites whose downloads stay with the browser, each with the hosts below it. */
  readonly excludedSites: readonly string[];
  /** Whether a download of a private window is captured. */
  readonly privateWindows: boolean;
}

/** The rules of an application that was told nothing, and of one the extension knows nothing of. */
export const OPEN_RULES: Rules = {
  fileTypes: [],
  minSize: undefined,
  excludedSites: [],
  privateWindows: false,
};

function texts(value: unknown): readonly string[] {
  return Array.isArray(value) ? value.filter((one): one is string => typeof one === "string") : [];
}

/**
 * The rules as the bridge wrote them. The wire leaves out what is empty, and what comes from
 * outside the extension is read field by field: a field that is not what it should be counts as
 * left out.
 */
export function readRules(value: unknown): Rules {
  const wire = (typeof value === "object" && value !== null ? value : {}) as Partial<
    Record<keyof BrowserRules, unknown>
  >;
  const minSize = wire.min_size;
  return {
    fileTypes: texts(wire.file_types).map((ending) => ending.toLowerCase()),
    minSize: typeof minSize === "number" && Number.isSafeInteger(minSize) ? minSize : undefined,
    excludedSites: texts(wire.excluded_sites).map((site) => site.toLowerCase()),
    privateWindows: wire.private_windows === true,
  };
}

/** What of a download the rules are asked about. */
export interface Judged {
  readonly url: string;
  readonly filename?: string | undefined;
  readonly size?: number | undefined;
}

/** The host of an address, in lower case, without brackets and without a dot at its end. */
function hostOf(url: string): string | undefined {
  try {
    const host = new URL(url).hostname.toLowerCase();
    const bare = host.replace(/^\[|\]$/gu, "").replace(/\.+$/u, "");
    return bare === "" ? undefined : bare;
  } catch {
    return undefined;
  }
}

function isOfTheSite(host: string, site: string): boolean {
  const bare = site.replace(/\.+$/u, "");
  return bare !== "" && (host === bare || host.endsWith(`.${bare}`));
}

/** The last part of the path of an address, where it looks like the name of a file. */
function lastSegmentOf(url: string): string | undefined {
  try {
    const segment = new URL(url).pathname.split("/").at(-1) ?? "";
    return segment.includes(".") ? segment : undefined;
  } catch {
    return undefined;
  }
}

/**
 * Why the rules leave a download to the browser, if they do: its site is left out, its kind is
 * not one that is captured, or it is smaller than the least size.
 */
export function leftByRules(rules: Rules, download: Judged): "site" | "kind" | "size" | undefined {
  const host = hostOf(download.url);
  if (host !== undefined && rules.excludedSites.some((site) => isOfTheSite(host, site))) {
    return "site";
  }
  if (rules.fileTypes.length > 0) {
    const name = download.filename ?? lastSegmentOf(download.url) ?? "";
    const dot = name.lastIndexOf(".");
    const ending = dot >= 0 ? name.slice(dot + 1).toLowerCase() : undefined;
    if (ending === undefined || !rules.fileTypes.includes(ending)) {
      return "kind";
    }
  }
  if (rules.minSize !== undefined && download.size !== undefined && download.size < rules.minSize) {
    return "size";
  }
  return undefined;
}
