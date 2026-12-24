import { describe, expect, it } from "vitest";

/**
 * What the lint holds of every file, held here of the extension as a whole, so that it is a
 * test that fails and not only a rule that could be switched off: the browser is called in one
 * module, and nothing in the extension names a way to the network.
 */
const sources = import.meta.glob<string>("./**/*.ts", {
  query: "?raw",
  import: "default",
  eager: true,
});

/** The files of the package beside the bundle: given to a browser as they stand. */
const packageFiles = import.meta.glob<string>("../public/**/*.js", {
  query: "?raw",
  import: "default",
  eager: true,
});

/** The sources that are the extension: what a browser is given to run. */
const shipped = Object.entries(sources).filter(
  ([path]) => !path.endsWith(".test.ts") && !path.startsWith("./test/"),
);

/** A source without its comments, in which a word may stand for what the code does not do. */
function code(source: string): string {
  return source.replace(/\/\*[\s\S]*?\*\//gu, "").replace(/^\s*\/\/.*$/gmu, "");
}

describe("the sources of the extension", () => {
  it("are all here", () => {
    expect(shipped.map(([path]) => path).sort()).toEqual([
      "./background.ts",
      "./bridge.ts",
      "./browser/api.ts",
      "./browser/page.ts",
      "./browser/real.ts",
      "./capture.ts",
      "./limits.ts",
      "./links.ts",
      "./media.ts",
      "./names.ts",
      "./node.d.ts",
      "./popup.ts",
      "./popupModel.ts",
      "./rules.ts",
      "./session.ts",
      "./start.ts",
      "./state.ts",
      "./status.ts",
      "./vite-env.d.ts",
      "./words.ts",
    ]);
  });

  // Written as texts, and made into one expression: a check of the whole repository reads
  // this file too, and would take the names in an expression for uses of them.
  const networkNames = [
    "fetch",
    "XMLHttpRequest",
    "WebSocket",
    "EventSource",
    "sendBeacon",
    "WebTransport",
    "RTCPeerConnection",
    "importScripts",
  ];
  const ways = new RegExp(`\\b(${networkNames.join("|")})\\b`, "u");

  it("name no way to the network: what leaves the extension leaves it as a message to the bridge", () => {
    for (const [path, source] of shipped) {
      expect(ways.exec(code(source))?.[0], path).toBeUndefined();
    }
    // The one way out: the browser's messaging to the bridge, named in one module and called
    // through the interface in one other.
    const senders = shipped
      .filter(([, source]) => /sendNativeMessage|sendToBridge\(/u.test(code(source)))
      .map(([path]) => path);
    expect(senders.sort()).toEqual(["./bridge.ts", "./browser/api.ts", "./browser/real.ts"]);
  });

  it("run in a page nothing but their own: a function of the one module, or the one file of the package, never text made into code (Phase 8, subphase 8G)", () => {
    // Every call that runs code in a page, with what it is given, in the sources at large.
    const calls = shipped.flatMap(([path, source]) =>
      [...code(source).matchAll(/executeScript\s*\(\s*\{([^}]*\{[^}]*\}[^}]*)\}/gu)].map(
        (found) => [path, found[1] ?? ""] as const,
      ),
    );
    expect(calls.map(([path]) => path)).toEqual(["./browser/real.ts", "./browser/real.ts"]);
    const packaged = Object.keys(packageFiles).map((path) => path.replace("../public/", ""));
    expect(packaged).toEqual(["find-media.js"]);
    for (const [, given] of calls) {
      expect(given).not.toMatch(/\bcode\s*:/u);
      const files = /files\s*:\s*\[([^\]]*)\]/u.exec(given)?.[1];
      const func = /func\s*:\s*([A-Za-z_$][\w$]*)/u.exec(given)?.[1];
      // One or the other: a file of the package, named as a text, or a function by its name.
      expect(files !== undefined || func !== undefined, given).toBe(true);
      if (files !== undefined) {
        // The names between double quotes, the pattern written as a text so that the check of
        // the repository, which reads no regular expression, is not put off by the quotes.
        const quoted = new RegExp('"([^"]*)"', "gu");
        const named = [...files.matchAll(quoted)].map((found) => found[1]);
        expect(named.length, given).toBeGreaterThan(0);
        for (const name of named) {
          expect(packaged, given).toContain(name);
        }
      }
    }
    // The file of the package stands alone, as a browser runs it: it imports nothing, exports
    // nothing, declares nothing at the top level, and names no way to the network.
    for (const [path, source] of Object.entries(packageFiles)) {
      const script = code(source);
      expect(script, path).not.toMatch(/\b(import|export|require)\b/u);
      expect(script, path).not.toMatch(ways);
      expect(script.trim(), path).toMatch(/^\(\(\) => \{[\s\S]*\}\)\(\);$/u);
    }
    // And no code is made from a text anywhere, nor loaded from an address: no `import()`.
    for (const [path, source] of shipped) {
      expect(/\bimport\s*\(/u.exec(code(source))?.[0], path).toBeUndefined();
    }
  });

  it("call the browser in one module, and make no code from text", () => {
    const browser = /\b(chrome|browser)\s*\.\s*[a-z]|\bglobalThis\b/u;
    for (const [path, source] of shipped) {
      if (path === "./browser/real.ts") {
        continue;
      }
      expect(browser.exec(code(source))?.[0], path).toBeUndefined();
    }
    for (const [path, source] of shipped) {
      expect(
        /\beval\s*\(|new\s+Function\b|innerHTML|outerHTML/u.exec(code(source))?.[0],
        path,
      ).toBeUndefined();
    }
  });
});
