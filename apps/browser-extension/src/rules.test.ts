import { describe, expect, it } from "vitest";

import { fileNameOf, isAddress, mimeOf, sizeOf, URL_BYTES } from "./limits";
import { leftByRules, OPEN_RULES, readRules, type Rules } from "./rules";
import { PLAIN, SECURE } from "./test/fakeBrowser";

describe("the limits of the bridge, held before a message is sent", () => {
  it("takes an address of http or https of at most 16 KiB, and no other", () => {
    expect(isAddress(`${SECURE}files.example/a.zip`)).toBe(true);
    expect(isAddress(`${PLAIN}files.example/a.zip`)).toBe(true);
    expect(isAddress(`${SECURE.toUpperCase()}FILES.EXAMPLE/A.ZIP`)).toBe(true);
    const longest = `${SECURE}files.example/${"a".repeat(URL_BYTES - 22)}`;
    expect(new TextEncoder().encode(longest)).toHaveLength(URL_BYTES);
    expect(isAddress(longest)).toBe(true);
    expect(isAddress(`${longest}a`)).toBe(false);
    // Counted in bytes, as the bridge counts: a letter of three bytes is three.
    expect(isAddress(`${SECURE}files.example/${"\u20ac".repeat((URL_BYTES - 22) / 3 + 1)}`)).toBe(
      false,
    );
    for (const none of [
      undefined,
      "",
      "files.example/a.zip",
      "data:text/plain,hello",
      `blob:${SECURE}files.example/0d7a`,
      `${"ftp" + "://"}files.example/a.zip`,
      "file:///C:/a.zip",
      `${SECURE}files.example/a\tb`,
      ` ${SECURE}files.example/a.zip`,
    ]) {
      expect(isAddress(none), String(none)).toBe(false);
    }
  });

  it("takes the last part of a path as the name of a file, of 1 to 255 bytes, and no name of a folder", () => {
    expect(fileNameOf("report.pdf")).toBe("report.pdf");
    expect(fileNameOf("C:\\Downloads\\report.pdf")).toBe("report.pdf");
    expect(fileNameOf("/home/somebody/Downloads/report.pdf")).toBe("report.pdf");
    expect(fileNameOf("n".repeat(255))).toBe("n".repeat(255));
    for (const none of [undefined, "", ".", "..", "/home/somebody/", "a\u0000b", "n".repeat(256)]) {
      expect(fileNameOf(none), String(none)).toBeUndefined();
    }
    // In bytes: 128 letters of two bytes each are one byte too many.
    expect(fileNameOf("\u00e9".repeat(127))).toBe("\u00e9".repeat(127));
    expect(fileNameOf("\u00e9".repeat(128))).toBeUndefined();
  });

  it("takes a kind of at most 255 bytes and a size that is a whole number above nothing", () => {
    expect(mimeOf("application/zip")).toBe("application/zip");
    expect(mimeOf("m".repeat(255))).toBe("m".repeat(255));
    for (const none of [undefined, "", "m".repeat(256), "text/plain\n"]) {
      expect(mimeOf(none), String(none)).toBeUndefined();
    }
    expect(sizeOf(4096, 8192)).toBe(4096);
    expect(sizeOf(-1, 8192)).toBe(8192);
    expect(sizeOf(undefined, Number.MAX_SAFE_INTEGER)).toBe(Number.MAX_SAFE_INTEGER);
    for (const none of [
      [],
      [-1, 0],
      [undefined, undefined],
      [1.5],
      [Number.MAX_SAFE_INTEGER + 1],
    ]) {
      expect(sizeOf(...none), String(none)).toBeUndefined();
    }
  });
});

describe("the rules of capture", () => {
  it("reads the rules as the bridge writes them, with what is left out as nothing", () => {
    // The wire leaves out what is empty.
    expect(readRules({})).toEqual(OPEN_RULES);
    expect(readRules(undefined)).toEqual(OPEN_RULES);
    expect(readRules("rules")).toEqual(OPEN_RULES);
    expect(
      readRules({
        file_types: ["ZIP", "pdf", 7],
        min_size: 1024,
        excluded_sites: ["Left.Example"],
        private_windows: true,
      }),
    ).toEqual({
      fileTypes: ["zip", "pdf"],
      minSize: 1024,
      excludedSites: ["left.example"],
      privateWindows: true,
    });
    // A field that is not what it should be counts as left out.
    expect(
      readRules({ file_types: "zip", min_size: "1024", excluded_sites: null, private_windows: 1 }),
    ).toEqual(OPEN_RULES);
  });

  it("leaves a download to the browser by its site, its kind or its size, in that order, and by nothing else", () => {
    const rules: Rules = {
      fileTypes: ["zip", "iso"],
      minSize: 1_000,
      excludedSites: ["left.example", "intranet"],
      privateWindows: false,
    };
    const file = `${SECURE}files.example/disc.iso`;
    expect(
      leftByRules(OPEN_RULES, { url: `${SECURE}left.example/readme`, size: 1 }),
    ).toBeUndefined();
    expect(leftByRules(rules, { url: file, size: 1_000 })).toBeUndefined();
    expect(leftByRules(rules, { url: file })).toBeUndefined();

    // The site: itself, a host below it, with a port, a user or a dot behind it; not a host
    // that only ends in its letters.
    for (const url of [
      `${SECURE}left.example/disc.iso`,
      `${SECURE}cdn.eu.left.example/disc.iso`,
      `${SECURE}LEFT.example:8443/disc.iso`,
      `${SECURE}somebody@left.example./disc.iso`,
      `${PLAIN}intranet/disc.iso`,
    ]) {
      expect(leftByRules(rules, { url, size: 5_000 }), url).toBe("site");
    }
    expect(leftByRules(rules, { url: `${SECURE}notleft.example/disc.iso` })).toBeUndefined();
    expect(leftByRules(rules, { url: `${SECURE}left.example.org/disc.iso` })).toBeUndefined();

    // The kind: by the name the browser determined, else by the last part of the address.
    expect(leftByRules(rules, { url: `${SECURE}files.example/tool.exe` })).toBe("kind");
    expect(leftByRules(rules, { url: `${SECURE}files.example/get?file=disc.iso` })).toBe("kind");
    expect(leftByRules(rules, { url: `${SECURE}files.example/readme` })).toBe("kind");
    expect(leftByRules(rules, { url: file, filename: "disc.iso.part" })).toBe("kind");
    expect(
      leftByRules(rules, { url: `${SECURE}files.example/get`, filename: "DISC.ISO" }),
    ).toBeUndefined();
    expect(
      leftByRules(rules, { url: `${SECURE}files.example/disc.iso?mirror=2#top` }),
    ).toBeUndefined();

    // The size, where the browser knows it.
    expect(leftByRules(rules, { url: file, size: 999 })).toBe("size");
    // And the site before the kind, the kind before the size.
    expect(leftByRules(rules, { url: `${SECURE}left.example/tool.exe`, size: 1 })).toBe("site");
    expect(leftByRules(rules, { url: `${SECURE}files.example/tool.exe`, size: 1 })).toBe("kind");
  });
});
