# Store review: the browser extension as it would be submitted (reference only)

**No submission to any store is planned** (D152, 2026-12-25): the owner decided on 2026-12-25 that the extension is not to be submitted to the Chrome Web Store, to Microsoft Edge Add-ons or to addons.mozilla.org (AMO), and is distributed by the owner alone, loaded unpacked. This document stays as a reference of what the stores would ask and of what the extension sends: should a submission ever be wanted, the stores' policies and the data declarations below would have to be checked again against the policies of that day and against the extension as it then is, since both move; and permanent installs on a standard release Firefox would need AMO's signing even for an unlisted add-on (a release Firefox refuses an unsigned add-on; a temporary load lasts a session; Developer Edition, Nightly and ESR can be set to accept unsigned ones). With that decision the list of hosts the media action was kept from (section 2.4) went from the packages: the stores' rule it answered binds nobody here.

Drafted in subphase 8G of Phase 8 (`phase-8-plan.md` §4.10, Decision H; `roadmap.md`, D150), and marked as reference only in 8H (D152). **Nothing has been submitted** (D8, D33): this is what the listing and the review forms of the Chrome Web Store and of addons.mozilla.org (AMO) would be given, written from the packages as they are built, so that the owner can read it against the code before anything is sent, and so that the manifests and the code are not changed for a store at the last moment. The packages are `apps/browser-extension/dist/{chrome,edge,firefox}`, one code base; Brave loads the package of Chrome; Microsoft Edge Add-ons takes the package of Edge with the same answers as the Chrome Web Store, in its own form.

What the extension does, in one sentence, for every store: **it hands the downloads of the browser to Packetloom, the download manager on this computer, and nothing else; it sends nothing anywhere but to that program, through the browser's native messaging, and it never fetches anything itself.**

## 1. What the extension sends, and where

Every message goes to the bridge program, `packetloom-bridge`, which the browser starts on this computer for one message and ends afterwards (`api.md` §2; `security.md` §7). The extension has no other way out: the lint, the build and a test of the repository refuse every network API (`fetch`, `XMLHttpRequest`, `WebSocket`, …), every remote address, every content script, every host permission at install, every `executeScript` with text, every `import()` and every script of a page loaded from outside the package (`xtask/src/sources.rs`, the checks `interface code uses no network API` and `the browser extension runs its own code alone`).

| When | What goes to the bridge | Since |
|---|---|---|
| A download begins in the browser, while the extension's switch is on | The address of the download, the address it was redirected to, the page it was started from, the file name the browser determined, the kind and the size the server stated, and whether the window was private. | 7E |
| The user chooses "Download link / selected links / all links with Packetloom" in the page's menu | The addresses of the links, and the page's address. | 7E |
| The user clicks "Find media on this page" in the popup | The page's address and the addresses of its `video`, `audio` and `source` elements (at most 100). Nothing else of the page: not its title (D150). | 8G |
| The user has granted "Use my session on this host" in the popup, and a download of that host begins | With the download: the cookies the browser would send to its address, and the browser's user agent, in that one message. Nothing of them is kept by the extension. | 8B |
| The popup opens, or the switch is moved, or at most once a minute before a capture | Nothing of the user: the question whether the application runs and what its rules are. | 7E |

Nothing is sent without the user's own act: a download the user started, an entry the user chose, a button the user clicked, a grant the user gave in the browser's own prompt. The extension keeps three values in the browser's storage: the switch, the last status, and the outcome of the last message (a reason and a count, never an address). Nothing of a private window's session is kept; a private window is left to the browser unless the application's rules say otherwise.

## 2. Chrome Web Store (and Microsoft Edge Add-ons)

### 2.1 Single purpose

"Packetloom Download Manager hands the downloads of this browser to Packetloom, the download manager installed on this computer, so that Packetloom fetches them: downloads you start, links you choose from the page's menu, and the media of a page you ask for. It talks only to Packetloom on this computer, through the browser's native messaging, and sends nothing to any server."

### 2.2 Permission justifications

Written as the dashboard asks them, one per permission, for the user and the reviewer.

| Permission | Justification |
|---|---|
| `downloads` | To learn that a download has begun in the browser (`onDeterminingFilename` in Chromium, `onCreated` in Firefox) and, when Packetloom has taken it, to cancel the browser's own download and erase it from the browser's list, so that the file is not fetched twice. The extension starts no download of its own and opens no file. |
| `contextMenus` | For the three entries of the page's menu: "Download link with Packetloom", "Download selected links with Packetloom", "Download all links with Packetloom". They offer links to Packetloom's window, where the user decides; nothing is added by the click alone. |
| `nativeMessaging` | The only way out of the extension: one message to `in.moneygoyal.packetloom`, the bridge program of Packetloom on this computer, and its one answer, for each download, each offer of links or media, and the status question. The bridge is started by the browser and ends after the message. |
| `storage` | Three values: whether the switch "Send the downloads of this browser to Packetloom" is on (kept), the last status Packetloom gave (until the browser ends), and what became of the last message (a reason and a count, never an address). |
| `activeTab` | For the user's own click only: to read the links of the page where the user chose an entry of the menu, and the media elements of the page where the user clicked "Find media on this page" in the popup. The page is read at that click and at no other time; no page is read at rest. |
| `scripting` | To run the extension's own code in that one tab at that one click: a function of the extension that reads the addresses of the page's links, or the file `find-media.js` of the package that reads the addresses of the page's `video`, `audio` and `source` elements. No code is made from text, no file outside the package is run, nothing else of the page is read, and nothing is changed in the page. |
| `cookies` (optional) | Only when the user clicks `Use my session on <host>` (the host of the page the user looks at) in the popup and allows it in the browser's own prompt. For a host so granted, the cookies the browser would send to a download's address go with that download to Packetloom on this computer, so that Packetloom can fetch a file that is behind the user's sign-in. Never without the grant; never kept; the user takes the grant back with "Forget" in the popup. |
| Optional host permissions `http://*/*`, `https://*/*` | Asked for host by host, with the cookies permission, at the user's click in the popup, under the scheme of the page: the pattern of that one host (or of its subdomains when the user ticks "and its subdomains"). No host is asked for at install. |

Remote code: **none**. The extension loads no code from outside its package, runs no code from text, and has no content script. The file `find-media.js` is part of the package and runs only at the user's click.

### 2.3 Data usage disclosures (privacy practices)

Collected or used, all of it handed to Packetloom on this computer and nowhere else:

- **Web history** — the addresses of downloads the user starts, of links the user chooses, of a page the user asks the media of and of the media elements on it.
- **User activity** — that a download was started in the browser, with the name, the kind and the size the browser determined for it (and nothing of clicks, keys or scrolling).
- **Website content** — only with the user's grant for a host: the cookies the browser would send to a download's address, and the browser's user agent. Nothing of a page's content is read otherwise: the media action reads addresses alone, not the page's title or text.

Not collected: personally identifiable information, health information, financial information, authentication information in the store's sense (no passwords, no user names), personal communications, location.

Certifications (all true): the data is not sold or transferred to third parties outside the approved use cases (it is handed to the user's own download manager on the user's own computer); it is not used or transferred for purposes unrelated to the single purpose; it is not used or transferred to determine creditworthiness or for lending purposes.

### 2.4 Prohibited-products and content policies

**As it stands since 8H (D152):** the packages carry no list of hosts any more, and "Find media on this page" is offered on every page of the web alike, a page of YouTube among them: with no submission planned, the rule below binds nobody, and the owner chose the feature whole. The popup and the Media page say that the features are for content the user has the right or the permission to download or copy. Were a submission ever wanted, the list would have to come back first, as this section had it. What the section said until then follows.

The Chrome Web Store names the downloading of YouTube videos among the grounds for removal (facilitation of unauthorised access to content). The packages carried a compiled-in list of hosts on which "Find media on this page" was not offered: `youtube.com` and every host below it, `youtu.be`, `youtube-nocookie.com` and `googlevideo.com`; the popup says "Finding media is not available on this site." there, and nothing is read from the page. The list is one for every package and store (Decision H), held by a test with each host and a subdomain of each, and by the build of each package, which refuses a package without it. The ordinary capture of a download the browser itself started is not affected by the list: it is the user's own download, and the extension adds no way to get it.

### 2.5 For the reviewer

- The extension needs Packetloom installed and registered with the browser (Settings, then Browsers, in Packetloom); without it every answer says that the application is not running and every download stays with the browser. The reviewer's notes should say where to get Packetloom for the test, or that the popup can be checked without it.
- The source of the packages is the repository; the packages are built with `pnpm --filter @dlm/browser-extension build` (Vite, three modes); the private key of the Chromium packages is the owner's and is not in the repository (D126). The manifest's public `key` gives the id `fgjcnmflifiimjdbalikfhmbafimdcbf`, which the bridge program is built for and accepts from no other extension.

## 3. addons.mozilla.org

### 3.1 Listing

The same description as section 2.1, with the name "Packetloom Download Manager" (the naming rule "<name> for Firefox" does not apply: the name does not use "Firefox").

### 3.2 Source code submission

The add-on is built from the repository with the same command; the packages hold minified code, and the source is given with the submission with the build instructions (policy 3.1). Every dependency comes from the npm registry through pnpm (`pnpm-lock.yaml`); no library of a third party is bundled into the package: the bundle holds the extension's own modules alone (of the protocol package of the repository it imports types only, which leave no code in the bundle).

### 3.3 `data_collection_permissions`

*(Reference only since D152: no AMO submission is planned, and nothing of this section is queued for the manifest or for `src/browser/real.ts`.)*

Firefox 140 and later show the data an add-on collects or transmits from `browser_specific_settings.gecko.data_collection_permissions`, and AMO requires the key of every add-on submitted since 3 November 2025. **The policies say in so many words that they apply to native messaging: "If the add-on uses native messaging, the Add-on Policies (including those related to user consent and control) apply to any data sent to the native application as well," and data transmission "refers to any data that is collected, used, transferred, shared, or handled outside of the add-on or the local browser."** The bridge is outside the add-on and the local browser, so `"required": ["none"]` would not be true of this add-on: the hand-offs of section 1 have to be declared, by the taxonomy of the Extension Workshop.

What the hand-offs are, by that taxonomy:

| Hand-off | Category | Why |
|---|---|---|
| The address, the redirect and the page of a download; the addresses of links; the address of a page | `browsingActivity` | "Information about the websites users visit, such as specific URLs." |
| That a download was started, and whether it was started in a private window (`incognito`, `capture.ts`; the engine's rules leave such a download to the browser unless the user said otherwise) | `websiteActivity` | "Actions, such as saving and downloading." |
| The addresses of the media elements of a page, at the click | `browsingActivity` | Addresses, read from the page's elements and from nothing else of the page: the script reads no title, no text and no link. |
| The name, the kind and the size the browser determined for a download, with the capture | `websiteActivity` | They describe the download the user started (the browser takes them from the server's answer for that download: `Content-Disposition`, `Content-Type`, `Content-Length`), and are read here as the action's own. A reviewer who reads them as "request and response information" would file them under `websiteContent`, which would then be required after all (the owner's call at the submission; the code does not change for it). |
| The cookies of a granted host, and the user agent, with a download | `websiteContent` | "Anything embedded, such as cookies, audio, page headers, and request and response information." (Not `authenticationInfo`, whose examples are passwords, user names and PINs; the cookies are the session, not the sign-in.) |

The user agent goes only with the cookies, so that the engine's request is accepted as the browser's; it is not `technicalAndInteraction`, which is the category of telemetry about the browser and the user, and nothing of that kind is sent for any purpose. **Every message also names the browser** (`browser`: `chrome`, `edge`, `brave`, `firefox` or `other`), which is the package's own name for itself, so that the window can say who offered what; the package of Chrome says `brave` where `navigator.brave` is present (`browser/real.ts`, `nameOf`), since Brave loads Chrome's package. It is one word that names the program sending the message, read here as no category of the taxonomy; a reviewer who reads it as "browser info" (`technicalAndInteraction`, which can only be optional) would have it declared so, and a user who declines it would then be sent as `other`, which the protocol allows — the owner's call at the submission, with the one of the row above.

**What `add_urls` sends, checked for the same claim**: the addresses of the links and the page's address, and nothing else — no title, no text of the links, no metadata (`src/links.ts`, `askLinks`). `offer_media` sends the page's address and the addresses of the media elements, and nothing else since D150. `capture` is the one message with more than addresses: the name, the kind and the size of the download, as the table has them, and with a grant the cookies and the user agent.

**Two ways to declare it** were put to the owner (D150, point 8):

- **(a) The page's title and the media addresses count as website content, so `websiteContent` is required**: `"required": ["browsingActivity", "websiteActivity", "websiteContent"]`, no optional category, with the per-host grant of the popup as the add-on's own further control over the cookies.
- **(b) The media action sends addresses alone**: the page's title is left out of `offer_media`, so that everything sent without a grant is addresses and the fact of a download: `"required": ["browsingActivity", "websiteActivity"]`, and `"optional": ["websiteContent"]` for the cookies, requested in the same `permissions.request` as the `cookies` permission (`data_collection: ["websiteContent"]`, on Firefox 140 and later alone, found by `permissions.getAll()` answering a `data_collection` key; a Chromium browser is given the request without it).

**The owner chose (b) on 2026-12-24.** The title is out of the offer (the script of the package reads nothing of a page but the addresses of its media elements; the bridge refuses a message with a title as a field the type does not have; the protocol's optional field of 8A stays declared and is none). What is written for the submission:

```json
"browser_specific_settings": {
  "gecko": {
    "id": "packetloom@moneygoyal.in",
    "strict_min_version": "140.0",
    "data_collection_permissions": {
      "required": ["browsingActivity", "websiteActivity"],
      "optional": ["websiteContent"]
    }
  }
}
```

and, on the same day, the grant of the session in `browser/real.ts` asks for `data_collection: ["websiteContent"]` beside `cookies` and the host's origins where `permissions.getAll()` answers a `data_collection` key, so that the consent for the cookies' category is given where the cookies are granted. **Neither is in the manifest today**: the manifest of Firefox says `128.0` and the test of the manifests holds it (`manifest.test.ts`), since the add-on is not submitted and the key would be refused by Firefox 128 to 139; both changes are made with the submission and not before (section 4).

### 3.4 `strict_min_version`

*(Reference only since D152: the manifest stays at `128.0`, and no change is queued.)*

The manifest of Firefox says `strict_min_version: "128.0"`, the first Firefox with `optional_host_permissions` (7E). The key `data_collection_permissions` is supported from Firefox 140 (desktop; 142 on Android, where the add-on is not offered): on 128 to 139 the key is ignored, the linter warns, and the policy (6.2.2) then wants a consent experience of the add-on's own, shown unmissably after the install, for those versions. The Extension Workshop's first option for a new add-on is to raise `strict_min_version` to `140.0`, which makes the built-in experience the one experience. **Decided (D150): `"strict_min_version": "140.0"` with the declaration, when the add-on is submitted, and `128.0` until then**; Firefox 140 was released in June 2025, and a user of 128 to 139 loses nothing but the add-on until the browser is updated. No `gecko_android` entry: the add-on is for the desktop, where Packetloom runs.

### 3.5 What else the reviewer sees

- The add-on is self-contained: no remote code, no remote new-tab page, no change of security headers, no library of a third party (policy 4).
- `activeTab` and `scripting` run the add-on's own code in a page at the user's click alone; `find-media.js` is a plain file of the package, readable as it is (policy 4.2, 3.1).
- The data transmitted is what the primary function needs and no more (policy 6, 6.1.2); browsing activity is transmitted only as part of the primary function (6.1.3); nothing of a private window's session is stored (6.3.2); nothing of the computer reaches a website (6.3.1: the add-on changes nothing in any page and sends nothing to any).
- The exclusion list of section 2.4 was the same in the package of Firefox: AMO's content policy wants add-ons lawful and as described, and the list kept the one feature a store has named out of the one place it has named it. Since 8H there is no list (D152); a submission would want it back.

## 4. What would be left for a submission (none is planned; D152)

- The list of hosts of section 2.4 back in `src/media.ts`, with its test, its check in the build and the popup's words, as 8G had them (`git show 5ed0c01:apps/browser-extension/src/media.ts`).
- The two changes of section 3.3 and 3.4, decided and not made: `data_collection_permissions` and `strict_min_version: "140.0"` in `apps/browser-extension/firefox/manifest.json` (with `manifest.test.ts`, which holds `128.0` today), and the request of `data_collection: ["websiteContent"]` with the grant in `src/browser/real.ts`. Both are made on the day of the submission, since the key is for Firefox 140 and later and the add-on is not submitted.
- Whether the name, the kind and the size of a captured download are `websiteActivity`, as read here, or `websiteContent` in the reviewer's reading (section 3.3): the owner's call at the submission; the code does not change for it.
- The trademark and commercial-use checks before publishing, and the Chrome manual check on the branded Chrome with the unpacked package, stay the owner's items (`reports/phase-7.md`).
- Nothing here has been sent to a store, and no store account has been opened by this project (D8, D33).
