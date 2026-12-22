import { describe, expect, it } from "vitest";

import brand from "../../../crates/ipc-protocol/src/brand.rs?raw";
import chrome from "../chrome/manifest.json";
import edge from "../edge/manifest.json";
import firefox from "../firefox/manifest.json";
import { EXTENSION_NAME, HOST_NAME, PRODUCT_NAME } from "./names";

/** A constant of `brand.rs`, the one place the names of the product are decided in. */
function ofTheBrand(name: string): string {
  const found = new RegExp(`pub const ${name}: &str = "([^"]*)";`, "u").exec(brand);
  if (found?.[1] === undefined) {
    throw new Error(`brand.rs has no ${name}`);
  }
  return found[1];
}

/** The id a Chromium browser gives an extension with this key: the hash of the key, in letters. */
async function idOfTheKey(key: string): Promise<string> {
  const der = Uint8Array.from(atob(key), (character) => character.charCodeAt(0));
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", der));
  return Array.from(
    digest.subarray(0, 16),
    (byte) => String.fromCharCode(97 + (byte >> 4)) + String.fromCharCode(97 + (byte & 15)),
  ).join("");
}

const PERMISSIONS = [
  "downloads",
  "contextMenus",
  "nativeMessaging",
  "storage",
  "activeTab",
  "scripting",
];

/**
 * What the user may grant later, from the popup (Phase 8, subphase 8B; docs/phase-8-plan.md,
 * section 2.2): the permission to read cookies, and the hosts it is read for, asked host by
 * host under its scheme. The two schemes apart: a pattern of `*://` would be covered by neither.
 */
const OPTIONAL_PERMISSIONS = ["cookies"];
const OPTIONAL_HOST_PERMISSIONS = ["http" + "://*/*", "https" + "://*/*"];

/** What a manifest could ask for beyond the six permissions, and none of the three does. */
const NOT_ASKED_FOR = [
  "host_permissions",
  "content_scripts",
  "content_security_policy",
  "externally_connectable",
  "web_accessible_resources",
  "declarative_net_request",
  "devtools_page",
  "sandbox",
  "update_url",
];

describe("the manifests of the three packages", () => {
  const manifests: [string, Record<string, unknown>][] = [
    ["chrome", chrome],
    ["edge", edge],
    ["firefox", firefox],
  ];

  it("ask for the six permissions of the plan and for nothing else at install: no host, no script in any page; the session is optional, host by host", () => {
    for (const [browser, manifest] of manifests) {
      expect(manifest.manifest_version, browser).toBe(3);
      expect(manifest.permissions, browser).toEqual(PERMISSIONS);
      expect(manifest.optional_permissions, browser).toEqual(OPTIONAL_PERMISSIONS);
      expect(manifest.optional_host_permissions, browser).toEqual(OPTIONAL_HOST_PERMISSIONS);
      for (const key of NOT_ASKED_FOR) {
        expect(manifest[key], `${browser}: ${key}`).toBeUndefined();
      }
      // The version is the package's, put in when a package is built.
      expect(manifest.version, browser).toBeUndefined();
    }
    // The first Firefox with optional host permissions is 128.
    expect(firefox.browser_specific_settings.gecko.strict_min_version).toBe("128.0");
    expect(chrome.minimum_chrome_version).toBe("116");
  });

  it("carry the names of the product, as the programs have them", () => {
    expect(PRODUCT_NAME).toBe(ofTheBrand("PRODUCT_NAME"));
    expect(HOST_NAME).toBe(ofTheBrand("HOST_NAME"));
    for (const [browser, manifest] of manifests) {
      expect(manifest.name, browser).toBe(EXTENSION_NAME);
      expect(manifest.short_name, browser).toBe(PRODUCT_NAME);
      expect(manifest.action, browser).toMatchObject({
        default_popup: "popup.html",
        default_title: PRODUCT_NAME,
      });
    }
    expect(EXTENSION_NAME).toBe("Packetloom Download Manager");
  });

  it("give the extension the id the bridge was built for: the hash of the key in Chrome and Edge, the add-on's id in Firefox", async () => {
    const id = ofTheBrand("EXTENSION_ID_CHROMIUM");
    expect(await idOfTheKey(chrome.key)).toBe(id);
    // One key for both, and so one id: Brave loads the package of Chrome.
    expect(edge.key).toBe(chrome.key);
    expect(ofTheBrand("EXTENSION_ORIGIN_CHROMIUM")).toBe(`chrome-extension://${id}/`);
    // The key is the public half, and is one: a private key says so in its first line.
    expect(chrome.key).toMatch(/^[A-Za-z0-9+/]+=*$/u);
    expect(atob(chrome.key)).not.toContain("PRIVATE");

    expect(firefox.browser_specific_settings.gecko.id).toBe(ofTheBrand("EXTENSION_ID_FIREFOX"));
    expect((firefox as Record<string, unknown>).key).toBeUndefined();
  });

  it("start the background script as each browser starts one", () => {
    expect(chrome.background).toEqual({ service_worker: "background.js", type: "module" });
    expect(edge.background).toEqual(chrome.background);
    expect(firefox.background).toEqual({ scripts: ["background.js"], type: "module" });
  });
});
