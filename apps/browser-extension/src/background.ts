import { realBrowser } from "./browser/real";
import { start } from "./start";

// The background script of the extension: a service worker in Chrome, Edge and Brave, an event
// page in Firefox.
start(realBrowser());
