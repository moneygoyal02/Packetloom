import { createContext, Script } from "node:vm";
import { describe, expect, it } from "vitest";

import script from "../public/find-media.js?raw";
import { PLAIN, SECURE } from "./test/fakeBrowser";

/**
 * The one script of the package that runs in a page, `public/find-media.js`, run here as a
 * browser runs a file it is given: as a script, whose value is that of its last statement, in
 * a page of the test's own making (Node's `vm`, declared in `node.d.ts`).
 */

/** An element of the page: a media element with what it plays, or a `source` with what it names. */
class FakeMediaElement {
  constructor(
    readonly currentSrc: string,
    readonly src: string,
  ) {}
}
class FakeSourceElement {
  constructor(readonly src: string) {}
}
class FakeOtherElement {
  readonly src = `${SECURE}cdn.example/not-media.png`;
}

/** Runs the script in a page that holds these elements. */
function runIn(elements: readonly object[], selectors: string[] = []): unknown {
  const page = {
    document: {
      title: "A page with a film, whose title is not read",
      querySelectorAll(selector: string): readonly object[] {
        selectors.push(selector);
        return elements;
      },
    },
    HTMLMediaElement: FakeMediaElement,
    HTMLSourceElement: FakeSourceElement,
  };
  return new Script(script, { filename: "find-media.js" }).runInNewContext(page);
}

describe("the script of the package that runs in a page", () => {
  it("answers with the addresses of the media elements: what each plays, or names, of http and https, each once, and nothing else of the page", () => {
    const selectors: string[] = [];
    const found = runIn(
      [
        new FakeMediaElement(`${SECURE}cdn.example/film.mp4`, `${SECURE}cdn.example/poster.mp4`),
        new FakeMediaElement("", `${PLAIN}cdn.example/sound.mp3`),
        new FakeSourceElement(`${SECURE}cdn.example/film.webm`),
        new FakeMediaElement(`blob:${SECURE}example.org/3f1c`, ""),
        new FakeSourceElement("data:audio/mp3;base64,AAAA"),
        new FakeSourceElement(`${SECURE}cdn.example/film.webm`),
        new FakeOtherElement(),
        new FakeSourceElement(`${SECURE}cdn.example/${"a".repeat(16 * 1024)}`),
        new FakeSourceElement(""),
      ],
      selectors,
    );
    expect(found).toEqual({
      urls: [
        `${SECURE}cdn.example/film.mp4`,
        `${PLAIN}cdn.example/sound.mp3`,
        `${SECURE}cdn.example/film.webm`,
      ],
    });
    expect(selectors).toEqual(["video, audio, source"]);
  });

  it("reads at most a hundred addresses, and runs in the same page twice", () => {
    const many = Array.from(
      { length: 150 },
      (_, index) => new FakeSourceElement(`${SECURE}cdn.example/${index}.mp4`),
    );
    const found = runIn(many) as { urls: string[] };
    expect(found.urls).toHaveLength(100);
    expect(found.urls[99]).toBe(`${SECURE}cdn.example/99.mp4`);

    // The browser runs a file in the page's world of the extension; a declaration at the top
    // level would stand in the way of the second run. The one script declares none.
    const page = {
      document: { querySelectorAll: (): object[] => [] },
      HTMLMediaElement: FakeMediaElement,
      HTMLSourceElement: FakeSourceElement,
    };
    const context = createContext(page);
    expect(new Script(script).runInContext(context)).toEqual({ urls: [] });
    expect(new Script(script).runInContext(context)).toEqual({ urls: [] });
  });

  it("stands on nothing outside itself: no import, no export, nothing of the extension, and no way to the network", () => {
    const code = script.replace(/\/\*[\s\S]*?\*\//gu, "").replace(/^\s*\/\/.*$/gmu, "");
    expect(code).not.toMatch(/\b(import|export|require)\b/u);
    expect(code).not.toMatch(/\b(chrome|browser)\s*\./u);
    // Written as texts, as `sources.test.ts` writes them: a check of the whole repository reads
    // this file too, and would take the names in an expression for uses of them.
    const ways = [
      "fetch",
      "XMLHttpRequest",
      "WebSocket",
      "EventSource",
      "sendBeacon",
      "WebTransport",
      "RTCPeerConnection",
      "importScripts",
      "eval",
    ];
    expect(code).not.toMatch(new RegExp(`\\b(${ways.join("|")})\\b`, "u"));
    expect(code).not.toMatch(/\bnew\s+Function\b|innerHTML|outerHTML/u);
    // What the page is asked for: the three kinds of elements, and no more: not the title
    // (D150), not the text, not the links.
    expect(code).toContain('querySelectorAll("video, audio, source")');
    expect(code.match(/document\.\w+/gu)).toEqual(["document.querySelectorAll"]);
  });
});
