import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./App";
import { EngineConnection } from "./bridge/engine";
import { createPageVisibility } from "./bridge/pageVisibility";
import { createTauriShell, type ShellBridge } from "./bridge/shell";
import { createTauriTransport } from "./bridge/tauriTransport";
import { runIsolationProbes } from "./diagnostics/isolation";
import { createAppStore } from "./state/appStore";
import { DownloadsData } from "./state/downloadsData";
import "./styles.css";

const shell = createTauriShell();
const connection = new EngineConnection(createTauriTransport(), {
  name: "dlm-desktop-ui",
  version: __APP_VERSION__,
});
const store = createAppStore(connection);
// What the page holds of the downloads. It follows them while the page can be seen, and the
// document says when that is.
const downloads = new DownloadsData(connection, createPageVisibility());

const container = document.getElementById("root");
if (container === null) {
  throw new Error("The page has no root element.");
}
createRoot(container).render(
  <StrictMode>
    <App
      store={store}
      downloads={downloads}
      connection={connection}
      shell={shell}
      interfaceVersion={__APP_VERSION__}
    />
  </StrictMode>,
);

void runIsolationSelfTestIfRequested(shell);

/** Runs only when the test harness started the application with a listener port to probe. */
async function runIsolationSelfTestIfRequested(bridge: ShellBridge): Promise<void> {
  try {
    const { isolation_test_port: port, isolation_test_outward: outward } =
      await bridge.diagnostics();
    if (port === null) {
      return;
    }
    // Let the interface connect and render first, so the test runs against the page as it is used.
    await store.getState().start();
    const results = await runIsolationProbes(port, outward ?? null);
    // The attempts must not have broken the page's own way to the shell: asked once more, and
    // said in the report, which goes over that same way.
    const bridgeReached = await bridge.diagnostics().then(
      () => true,
      () => false,
    );
    await bridge.reportIsolation(results, bridgeReached);
  } catch {
    // Without a report the harness fails the test, which is the correct result.
  }
}
