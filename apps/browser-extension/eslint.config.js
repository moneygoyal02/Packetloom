import tseslint from "typescript-eslint";

// The extension sends nothing anywhere but the bridge (docs/security.md, section 7;
// docs/phase-7-plan.md, section 4.8). These rules stop network code from being written at all:
// there is no place in the extension where one of these names is allowed.
const network = "The extension sends nothing anywhere but the bridge. It names no network API.";
const networkGlobals = [
  "fetch",
  "XMLHttpRequest",
  "WebSocket",
  "EventSource",
  "WebTransport",
  "RTCPeerConnection",
  "importScripts",
];
const networkProperties = [
  ...networkGlobals.flatMap((name) => [
    { object: "window", property: name, message: network },
    { object: "globalThis", property: name, message: network },
    { object: "self", property: name, message: network },
  ]),
  { object: "navigator", property: "sendBeacon", message: network },
];

// Every call of the browser's own APIs goes through one module, src/browser/real.ts, behind the
// interface of src/browser/api.ts, which the tests put a browser of their own behind. No other
// module names the browser.
const browser =
  "The browser's APIs are called in src/browser/real.ts and nowhere else. Take a BrowserApi instead.";
const browserGlobals = ["chrome", "browser"];
const browserProperties = browserGlobals.flatMap((name) => [
  { object: "window", property: name, message: browser },
  { object: "globalThis", property: name, message: browser },
  { object: "self", property: name, message: browser },
]);

// What the popup shows comes from the bridge and from the browser. All of it is shown as text.
const markup = "Text is shown as text. Nothing hands the document markup.";
const markupSyntax = [
  {
    selector: "AssignmentExpression[left.property.name=/^(innerHTML|outerHTML|srcdoc)$/]",
    message: markup,
  },
  {
    selector:
      "CallExpression[callee.property.name=/^(insertAdjacentHTML|setHTMLUnsafe|createContextualFragment|parseFromString)$/]",
    message: markup,
  },
  {
    selector: "CallExpression[callee.object.name='document'][callee.property.name=/^write(ln)?$/]",
    message: markup,
  },
  // No code is made from text, in the extension's pages or in the pages it reads links from.
  { selector: "CallExpression[callee.name='eval']", message: "No code is made from text." },
  { selector: "NewExpression[callee.name='Function']", message: "No code is made from text." },
];

export default tseslint.config(
  { ignores: ["dist/**"] },
  ...tseslint.configs.strict,
  {
    // The sources, the build, and the one script of the package that runs in a page (Phase 8,
    // subphase 8G), which is given to a browser as it stands.
    files: ["src/**/*.ts", "vite.config.ts", "public/**/*.js"],
    rules: {
      "no-restricted-globals": [
        "error",
        ...networkGlobals.map((name) => ({ name, message: network })),
        ...browserGlobals.map((name) => ({ name, message: browser })),
      ],
      "no-restricted-properties": ["error", ...networkProperties, ...browserProperties],
      "no-restricted-syntax": ["error", ...markupSyntax],
    },
  },
  {
    // The one place that names the browser. It names no network API either.
    files: ["src/browser/real.ts"],
    rules: {
      "no-restricted-globals": [
        "error",
        ...networkGlobals.map((name) => ({ name, message: network })),
      ],
      "no-restricted-properties": ["error", ...networkProperties],
    },
  },
);
