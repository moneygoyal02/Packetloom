import type { Plugin } from "vite";
import { defineConfig } from "vitest/config";

import chromeManifest from "./chrome/manifest.json" with { type: "json" };
import edgeManifest from "./edge/manifest.json" with { type: "json" };
import firefoxManifest from "./firefox/manifest.json" with { type: "json" };
import packageManifest from "./package.json" with { type: "json" };

// One package for each browser (docs/phase-7-plan.md, section 4.8): `vite build --mode chrome`,
// `--mode edge` and `--mode firefox` each write dist/<browser>/ with the manifest of that
// browser, the background script, the popup and the icons. Brave loads the package of Chrome.
const MANIFESTS = { chrome: chromeManifest, edge: edgeManifest, firefox: firefoxManifest };
type Browser = keyof typeof MANIFESTS;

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
 * held here of what a browser is given to run, whatever the bundler put in.
 */
function packageOf(browser: Browser): Plugin {
  return {
    name: "packetloom-extension-package",
    generateBundle(_options, bundle) {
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
