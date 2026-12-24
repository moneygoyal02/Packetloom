import { realBrowser } from "./browser/real";
import {
  findMedia,
  forget,
  grant,
  switchTo,
  viewOf,
  type PopupView,
  type Site,
} from "./popupModel";

// The popup: the view of `popupModel.ts` put into the document, as text. Nothing here decides
// anything. A grant is asked for in the handler of the click itself (Phase 8, subphase 8B).
const api = realBrowser();

function element<Kind extends HTMLElement>(id: string, kind: new () => Kind): Kind | undefined {
  const found = document.getElementById(id);
  return found instanceof kind ? found : undefined;
}

const application = element("application", HTMLParagraphElement);
const capture = element("capture", HTMLInputElement);
const rules = element("rules", HTMLParagraphElement);
const last = element("last", HTMLParagraphElement);
const without = element("without", HTMLParagraphElement);
const allowWithout = element("allow-without", HTMLButtonElement);
const tabGranted = element("tab-granted", HTMLParagraphElement);
const useSession = element("use-session", HTMLButtonElement);
const subdomainsLabel = element("subdomains-label", HTMLLabelElement);
const subdomains = element("subdomains", HTMLInputElement);
const noTab = element("no-tab", HTMLParagraphElement);
const granted = element("granted", HTMLUListElement);
const media = element("find-media", HTMLButtonElement);
const mediaNote = element("media-note", HTMLParagraphElement);

/** What the buttons act on, as the view last said it. */
let tabSite: Site | undefined;
let withoutSite: Site | undefined;

function sentence(target: HTMLElement | undefined, text: string | undefined): void {
  if (target === undefined) {
    return;
  }
  target.textContent = text ?? "";
  target.hidden = text === undefined;
}

function showGranted(origins: readonly string[]): void {
  if (granted === undefined) {
    return;
  }
  granted.replaceChildren();
  for (const origin of origins) {
    const item = document.createElement("li");
    const name = document.createElement("span");
    name.textContent = origin;
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = "Forget";
    button.setAttribute("aria-label", `Forget ${origin}`);
    button.addEventListener("click", () => {
      void forget(api, origin).then(show);
    });
    item.append(name, " ", button);
    granted.append(item);
  }
}

function show(view: PopupView): void {
  sentence(application, view.application);
  sentence(rules, view.rules);
  sentence(last, view.last);
  if (capture !== undefined) {
    capture.checked = view.on;
    capture.disabled = false;
  }
  const session = view.session;
  tabSite = session.tab;
  withoutSite = session.without;
  sentence(
    without,
    session.without === undefined
      ? undefined
      : `The last download was captured without your session: ${session.without.host}.`,
  );
  sentence(
    allowWithout,
    session.without === undefined ? undefined : `Use my session on ${session.without.host}`,
  );
  sentence(
    tabGranted,
    session.tab !== undefined && session.tabGranted
      ? `Your session is used on ${session.tab.host}.`
      : undefined,
  );
  const offer = session.tab !== undefined && !session.tabGranted;
  sentence(useSession, offer ? `Use my session on ${session.tab?.host ?? ""}` : undefined);
  if (subdomainsLabel !== undefined) {
    subdomainsLabel.hidden = !offer;
  }
  if (noTab !== undefined) {
    noTab.hidden = session.tab !== undefined;
  }
  showGranted(session.granted);
  if (media !== undefined) {
    media.hidden = !view.media.offered;
    media.disabled = false;
  }
  sentence(mediaNote, view.media.note);
}

if (capture !== undefined) {
  capture.disabled = true;
  capture.addEventListener("change", () => {
    void switchTo(api, capture.checked).then(show);
  });
}
useSession?.addEventListener("click", () => {
  if (tabSite !== undefined) {
    void grant(api, tabSite, subdomains?.checked === true).then(show);
  }
});
allowWithout?.addEventListener("click", () => {
  if (withoutSite !== undefined) {
    void grant(api, withoutSite, false).then(show);
  }
});
media?.addEventListener("click", () => {
  // One click at a time: the button waits, disabled, until the view says what became of it.
  media.disabled = true;
  void findMedia(api).then(show);
});
void viewOf(api).then(show);
