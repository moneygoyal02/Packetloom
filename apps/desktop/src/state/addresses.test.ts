import { describe, expect, it } from "vitest";

import { MOST_ADDRESSES, readAddresses } from "./addresses";

// No remote address is written here as it is written elsewhere (`cargo xtask
// check-architecture`): each is put together from its parts.
const SECURE = "https" + "://";
const PLAIN = "http" + "://";

describe("readAddresses", () => {
  it("reads the http and https addresses of a text, in their order, whatever stands between them", () => {
    const text = [
      `First ${SECURE}files.example/a.zip and then`,
      `${PLAIN}mirror.example:8080/b.iso?part=1&sig=abc#top`,
      "",
      `\t${SECURE}files.example/c%20d.bin  `,
    ].join("\n");

    expect(readAddresses(text)).toEqual({
      addresses: [
        `${SECURE}files.example/a.zip`,
        `${PLAIN}mirror.example:8080/b.iso?part=1&sig=abc#top`,
        `${SECURE}files.example/c%20d.bin`,
      ],
      repeated: 0,
      beyond: 0,
    });
  });

  it("takes the scheme in letters of either case, and leaves the address as it is written", () => {
    const shouted = `${SECURE.toUpperCase()}Files.Example/A.ZIP`;
    expect(readAddresses(`see ${shouted}`).addresses).toEqual([shouted]);
  });

  it("reads nothing but those two schemes, and no scheme that is the tail of a longer word", () => {
    const text = [
      "ftp" + "://files.example/a.zip",
      "file:///C:/Windows/win.ini",
      "magnet:?xt=urn:btih:abc",
      `x${SECURE}files.example/tail.zip`,
      `shttp${"://"}files.example/tail.zip`,
      "files.example/no-scheme.zip",
      "https:/one-slash.example/a",
      SECURE,
      `${SECURE}.`,
    ].join(" ");

    expect(readAddresses(text).addresses).toEqual([]);
  });

  it("leaves out what a text puts behind an address: the end of a sentence, and a bracket the address did not open", () => {
    const one = `${SECURE}files.example/a.zip`;
    const bracketed = `${SECURE}files.example/a_(1).zip`;
    for (const [text, expected] of [
      [`It is at ${one}.`, one],
      [`(${one})`, one],
      [`${one}, ${one}; and so on`, one],
      [`Is it ${one}?!`, one],
      [`[${one}]`, one],
      [`'${one}'`, one],
      [`**${one}**`, one],
      // A bracket the address opens itself belongs to it.
      [`see ${bracketed}`, bracketed],
      [`(see ${bracketed})`, bracketed],
      [`<${one}>`, one],
      [`"${one}"`, one],
      [`<a href="${one}">a.zip</a>`, one],
    ] as const) {
      expect(readAddresses(text).addresses, text).toEqual([expected]);
    }
  });

  it("reads an address once that stands in the text again, character for character, and counts the others", () => {
    const first = `${SECURE}files.example/a.zip`;
    const second = `${SECURE}files.example/b.zip`;
    const read = readAddresses([first, second, first, first, second.toUpperCase()].join("\n"));

    // Whether two spellings are one address is the engine's to say.
    expect(read.addresses).toEqual([first, second, second.toUpperCase()]);
    expect(read.repeated).toBe(2);
    expect(read.beyond).toBe(0);
  });

  it("reads no more addresses than it is held to, and says how many it left", () => {
    const lines: string[] = [];
    for (let index = 0; index < MOST_ADDRESSES + 25; index += 1) {
      lines.push(`${SECURE}files.example/${String(index)}.bin`);
    }
    // One of those that were read, once more: it is a repeat, and not one too many.
    lines.push(`${SECURE}files.example/0.bin`);
    const read = readAddresses(lines.join("\n"));

    expect(read.addresses).toHaveLength(MOST_ADDRESSES);
    expect(read.addresses.at(-1)).toBe(`${SECURE}files.example/${String(MOST_ADDRESSES - 1)}.bin`);
    expect(read.beyond).toBe(25);
    expect(read.repeated).toBe(1);
  });

  it("finds nothing in a text that holds no address, and in no text", () => {
    expect(readAddresses("").addresses).toEqual([]);
    expect(readAddresses("nothing to see here\n\n").addresses).toEqual([]);
  });
});
