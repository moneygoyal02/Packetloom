/**
 * The limits of the bridge (docs/api.md, section 2.3), held by the extension before it sends:
 * a message the bridge would refuse is not sent. The bridge holds them again, and the engine
 * after it.
 */

/** The longest address, in bytes. */
export const URL_BYTES = 16 * 1024;
/** The longest name of a file, in bytes. */
export const FILE_NAME_BYTES = 255;
/** The longest kind of a file, in bytes. */
export const MIME_BYTES = 255;
/** The most links one offer holds. */
export const MOST_LINKS = 1_000;
/** The most cookies a capture carries (Phase 8, subphase 8B). */
export const COOKIES_MOST = 200;
/** The longest name and the longest value of a cookie, in bytes. */
export const COOKIE_NAME_BYTES = 4 * 1024;
export const COOKIE_VALUE_BYTES = 4 * 1024;
/** The longest path of a cookie, in bytes. */
export const COOKIE_PATH_BYTES = 1024;
/** The longest `Cookie` header the records of a capture may make, in bytes. */
export const COOKIE_HEADER_BYTES = 16 * 1024;
/** The longest user agent, in bytes. */
export const USER_AGENT_BYTES = 1024;
/** The most addresses an offer of media holds (Phase 8, subphase 8G). */
export const MEDIA_URLS_MOST = 100;

const encoder = new TextEncoder();

/** How many bytes a text is, as the bridge counts them: in UTF-8. */
export function bytesOf(text: string): number {
  return encoder.encode(text).length;
}

// An address of `http` or `https`, in letters of either case.
const WEB_ADDRESS = /^https?:\/\//iu;
const CONTROL_CHARACTER = /\p{Cc}/u;

/** Whether a text is an address the bridge takes: of `http` or `https`, at most 16 KiB. */
export function isAddress(url: string | undefined): url is string {
  return (
    url !== undefined &&
    WEB_ADDRESS.test(url) &&
    !CONTROL_CHARACTER.test(url) &&
    bytesOf(url) <= URL_BYTES
  );
}

/**
 * The name of a file as the bridge takes one, from what the browser calls the file: the last
 * part of a path (Firefox gives the whole path, with the separators of its system), of 1 to
 * 255 bytes, and not a name of a folder. `undefined` where there is no such name: the message
 * then names no file, and the engine finds the name itself.
 */
export function fileNameOf(filename: string | undefined): string | undefined {
  if (filename === undefined) {
    return undefined;
  }
  const name = filename.split(/[\\/]/u).at(-1) ?? "";
  if (name === "" || name === "." || name === ".." || CONTROL_CHARACTER.test(name)) {
    return undefined;
  }
  return bytesOf(name) <= FILE_NAME_BYTES ? name : undefined;
}

/** The kind of a file as the bridge takes one, or `undefined`. */
export function mimeOf(mime: string | undefined): string | undefined {
  if (mime === undefined || mime === "" || CONTROL_CHARACTER.test(mime)) {
    return undefined;
  }
  return bytesOf(mime) <= MIME_BYTES ? mime : undefined;
}

/** A size as the bridge takes one: a whole number above nothing that is exact on the wire. */
export function sizeOf(...stated: readonly (number | undefined)[]): number | undefined {
  return stated.find(
    (size): size is number => size !== undefined && Number.isSafeInteger(size) && size > 0,
  );
}
