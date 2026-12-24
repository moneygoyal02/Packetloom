import { readFileSync } from "node:fs";
import type { Plugin } from "vite";
import { defineConfig } from "vitest/config";

import chromeManifest from "./chrome/manifest.json" with { type: "json" };
import edgeManifest from "./edge/manifest.json" with { type: "json" };
import firefoxManifest from "./firefox/manifest.json" with { type: "json" };
import packageManifest from "./package.json" with { type: "json" };

// One package for each browser (docs/phase-7-plan.md, section 4.8): `vite build --mode chrome`,
// `--mode edge` and `--mode firefox` each write dist/<browser>/ with the manifest of that
// browser, the background script, the popup, the icons, and since Phase 8 (subphase 8G) the
// one script that runs in a page, `public/find-media.js`, as it stands. Brave loads the
// package of Chrome.
const MANIFESTS = { chrome: chromeManifest, edge: edgeManifest, firefox: firefoxManifest };
type Browser = keyof typeof MANIFESTS;

/** The files of the package beside the bundle, which a browser is given as they stand. */
const PACKAGE_SCRIPTS = ["find-media.js"];

/**
 * The hosts the media action is not offered on (Decision H of Phase 8), read from the one place
 * they are written, `src/media.ts`, as text: the build does not run the sources, and the list
 * has to be in every package as written there.
 */
function excludedHosts(): string[] {
  const source = readFileSync(new URL("./src/media.ts", import.meta.url), "utf8");
  const list = /EXCLUDED_HOSTS: readonly string\[\] = \[([^\]]*)\]/u.exec(source)?.[1];
  if (list === undefined) {
    throw new Error("src/media.ts does not write the list of hosts in the form the build reads");
  }
  const hosts = [...list.matchAll(/"([^"]+)"/gu)].map((found) => found[1] ?? "");
  if (hosts.length === 0) {
    throw new Error("src/media.ts lists no host");
  }
  return hosts;
}

function browserOf(mode: string): Browser {
  return mode === "edge" || mode === "firefox" ? mode : "chrome";
}

/** What no file of a built package may name: the extension sends nothing but to the bridge. */
const NETWORK_APIS = [
  "fetch",
  "XMLHttpRequest",
  "WebSocket",
  "EventSource",
  "sendBeacon",
  "WebTransport",
  "RTCPeerConnection",
  "importScripts",
];

/**
 * Writes the manifest of the browser beside what is built, with the version of the package, and
 * refuses a build in which a script names a network API: what the lint holds of the sources is
 * held here of what a browser is given to run, whatever the bundler put in. The script of the
 * package that runs in a page is held to the same, and to standing alone; and the hosts the
 * media action is not offered on (Decision H of Phase 8) have to be in every package.
 */
function packageOf(browser: Browser): Plugin {
  return {
    name: "packetloom-extension-package",
    generateBundle(_options, bundle) {
      let code = "";
      for (const [file, output] of Object.entries(bundle)) {
        const text =
          output.type === "chunk"
            ? output.code
            : file.endsWith(".html")
              ? String(output.source)
              : "";
        for (const name of NETWORK_APIS) {
          if (new RegExp(`\\b${name}\\b`, "u").test(text)) {
            this.error(`${file} names ${name}: a built package names no network API`);
          }
        }
        if (output.type === "chunk") {
          code += `${output.code}\n`;
        }
      }
      for (const host of excludedHosts()) {
        // As a text, in whichever quotes the bundler writes one.
        if (!new RegExp(`["'\`]${host.replaceAll(".", "\\.")}["'\`]`, "u").test(code)) {
          this.error(`the package of ${browser} does not carry the host ${host} of the list`);
        }
      }
      for (const file of PACKAGE_SCRIPTS) {
        // Read without its comments, as `check-architecture` reads it: a word in a comment
        // says what the code does not do.
        const script = readFileSync(new URL(`./public/${file}`, import.meta.url), "utf8")
          .replace(/\/\*[\s\S]*?\*\//gu, "")
          .replace(/^\s*\/\/.*$/gmu, "");
        for (const name of [...NETWORK_APIS, "import", "export", "require"]) {
          if (new RegExp(`\\b${name}\\b`, "u").test(script)) {
            this.error(`public/${file} names ${name}: the script of the package stands alone`);
          }
        }
      }
      const manifest = { ...MANIFESTS[browser], version: packageManifest.version };
      this.emitFile({
        type: "asset",
        fileName: "manifest.json",
        source: `${JSON.stringify(manifest, null, 2)}\n`,
      });
    },
  };
}

export default defineConfig(({ mode }) => {
  const browser = browserOf(mode);
  return {
    // The pages of an extension are files of the package: every path in them is relative.
    base: "./",
    plugins: [packageOf(browser)],
    define: {
      __BROWSER__: JSON.stringify(browser),
    },
    clearScreen: false,
    build: {
      target: ["es2022", "chrome116", "firefox121"],
      outDir: `dist/${browser}`,
      emptyOutDir: true,
      sourcemap: false,
      // Vite's own helper for preloading modules asks the network for them. The package has
      // three small scripts and needs none of it.
      modulePreload: false,
      rollupOptions: {
        input: { background: "src/background.ts", popup: "popup.html" },
        output: {
          entryFileNames: "[name].js",
          chunkFileNames: "chunks/[name].js",
          assetFileNames: "assets/[name][extname]",
        },
      },
    },
    test: {
      // The extension's logic stands on an interface of the browser, which the tests put a
      // browser of their own behind: no document, no browser, plain Node.
      environment: "node",
      include: ["src/**/*.test.ts"],
    },
  };
});
