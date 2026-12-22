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
      "./names.ts",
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

  it("name no way to the network: what leaves the extension leaves it as a message to the bridge", () => {
    // Written as texts, and made into one expression: a check of the whole repository reads
    // this file too, and would take the names in an expression for uses of them.
    const names = [
      "fetch",
      "XMLHttpRequest",
      "WebSocket",
      "EventSource",
      "sendBeacon",
      "WebTransport",
      "RTCPeerConnection",
      "importScripts",
    ];
    const ways = new RegExp(`\\b(${names.join("|")})\\b`, "u");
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
