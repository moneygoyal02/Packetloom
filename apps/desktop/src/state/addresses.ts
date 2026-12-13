/** The most addresses that are read out of one text. */
export const MOST_ADDRESSES = 10_000;

/** What a text was found to hold. */
export interface AddressesRead {
  /** The addresses, each once, in the order in which they stand in the text. */
  readonly addresses: readonly string[];
  /** How many stood in the text a further time, and were left out. */
  readonly repeated: number;
  /** How many more the text holds than are read at once. */
  readonly beyond: number;
}

// An address begins with its scheme, written in letters of either case, and goes on to the next
// space, or to a character in which a text holds an address and which no address is written
// with: an angle bracket or a quotation mark. A scheme that follows a letter or a digit is the
// tail of a longer word.
const ADDRESS = /(?<![\p{L}\p{N}])https?:\/\/[^\s<>"]+/giu;

/** An address that names something behind its scheme. A scheme by itself is no address. */
const NAMES_SOMETHING = /^https?:\/\/./iu;

/** What ends a sentence or a clause, and stands behind an address more often than in it. */
const AFTER_AN_ADDRESS = new Set([".", ",", ";", ":", "!", "?", "'", "*"]);

/** The brackets a text puts round an address, each closing one with the one that opens it. */
const BRACKETS: Readonly<Record<string, string>> = { ")": "(", "]": "[", "}": "{" };

function count(text: string, character: string): number {
  let found = 0;
  for (const one of text) {
    if (one === character) {
      found += 1;
    }
  }
  return found;
}

/**
 * An address without what a text put behind it: the full stop of its sentence, and a bracket
 * that closes one the address did not open.
 */
function withoutWhatFollows(found: string): string {
  let address = found;
  for (;;) {
    const last = address.at(-1);
    if (last === undefined) {
      return address;
    }
    const opens = BRACKETS[last];
    const closesNothing = opens !== undefined && count(address, last) > count(address, opens);
    if (!AFTER_AN_ADDRESS.has(last) && !closesNothing) {
      return address;
    }
    address = address.slice(0, -1);
  }
}

/**
 * Reads a text for the `http` and `https` addresses in it (docs/phase-5b-plan.md, section
 * 4.5): the text of a paste, of a drop, or of a file. Nothing is asked of anybody, and nothing
 * is judged: whether an address is one the engine takes is the engine's to say, address by
 * address. An address that stands in the text a second time, character for character, is read
 * once.
 */
export function readAddresses(text: string): AddressesRead {
  const seen = new Set<string>();
  let repeated = 0;
  let beyond = 0;
  for (const [found] of text.matchAll(ADDRESS)) {
    const address = withoutWhatFollows(found);
    if (!NAMES_SOMETHING.test(address)) {
      continue;
    }
    if (seen.has(address)) {
      repeated += 1;
    } else if (seen.size >= MOST_ADDRESSES) {
      beyond += 1;
    } else {
      seen.add(address);
    }
  }
  return { addresses: [...seen], repeated, beyond };
}
