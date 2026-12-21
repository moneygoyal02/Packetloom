import { realBrowser } from "./browser/real";
import { switchTo, viewOf, type PopupView } from "./popupModel";

// The popup: the view of `popupModel.ts` put into the document, as text. Nothing here decides
// anything.
const api = realBrowser();

function element<Kind extends HTMLElement>(id: string, kind: new () => Kind): Kind | undefined {
  const found = document.getElementById(id);
  return found instanceof kind ? found : undefined;
}

const application = element("application", HTMLParagraphElement);
const capture = element("capture", HTMLInputElement);
const rules = element("rules", HTMLParagraphElement);
const last = element("last", HTMLParagraphElement);

function sentence(target: HTMLParagraphElement | undefined, text: string | undefined): void {
  if (target === undefined) {
    return;
  }
  target.textContent = text ?? "";
  target.hidden = text === undefined;
}

function show(view: PopupView): void {
  sentence(application, view.application);
  sentence(rules, view.rules);
  sentence(last, view.last);
  if (capture !== undefined) {
    capture.checked = view.on;
    capture.disabled = false;
  }
}

if (capture !== undefined) {
  capture.disabled = true;
  capture.addEventListener("change", () => {
    void switchTo(api, capture.checked).then(show);
  });
}
void viewOf(api).then(show);
