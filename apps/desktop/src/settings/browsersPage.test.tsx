import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect } from "react";
import { describe, expect, it } from "vitest";
import { useStore } from "zustand";

import { EngineConnection } from "../bridge/engine";
import { createAppStore, type AppStore } from "../state/appStore";
import { DownloadsData } from "../state/downloadsData";
import { ManualVisibility } from "../state/visibility";
import { FakeEngine } from "../test/fakeEngine";
import { rulesOf } from "./BrowsersPage";
import { SettingsDialog } from "./SettingsDialog";

// The page of the browsers (Phase 7, subphase 7F; docs/phase-7-plan.md, sections 4.9 and 16).

function Harness({
  store,
  connection,
  records,
}: {
  store: AppStore;
  connection: EngineConnection;
  records: DownloadsData;
}) {
  const settings = useStore(store, (state) => state.settings);
  const error = useStore(store, (state) => state.settingsError);
  const engine = useStore(store, (state) => state.engine);
  useEffect(() => {
    void store.getState().start();
  }, [store]);
  return (
    <SettingsDialog
      shown="browsers"
      settings={settings}
      error={error}
      engine={engine}
      interfaceVersion="0.1.0"
      onChange={(patch) => {
        void store.getState().updateSettings(patch);
      }}
      change={(patch) => store.getState().changeSettings(patch)}
      onReload={() => Promise.resolve()}
      connection={connection}
      records={records}
      onClose={() => undefined}
    />
  );
}

async function renderPage(engine = new FakeEngine()) {
  const connection = new EngineConnection(engine, { name: "test", version: "1" });
  const store = createAppStore(connection);
  const records = new DownloadsData(connection, new ManualVisibility(true));
  render(<Harness store={store} connection={connection} records={records} />);
  await screen.findByRole("tab", { name: "Browsers" });
  return { engine, store, user: userEvent.setup() };
}

function page() {
  return within(screen.getByRole("tabpanel"));
}

/** The part of the page with the browsers of the computer. */
function registration() {
  return within(page().getByRole("region", { name: "The browsers of this computer" }));
}

function browser(name: string) {
  return within(page().getByRole("group", { name }));
}

function settingsSent(engine: FakeEngine): unknown[] {
  return engine.requests
    .filter((request) => request.method === "settings.set")
    .map((request) => request.params);
}

const NO_RULES = {
  file_types: [],
  excluded_sites: [],
  private_windows: false,
  local_network: false,
};

describe("the page of the browsers", () => {
  it("reads the rules as the engine sends them, with what holds its default left out", () => {
    expect(rulesOf(undefined)).toEqual(NO_RULES);
    expect(rulesOf({})).toEqual(NO_RULES);
    expect(rulesOf({ file_types: ["zip"], min_size: 1024, local_network: true })).toEqual({
      ...NO_RULES,
      file_types: ["zip"],
      min_size: 1024,
      local_network: true,
    });
  });

  it("switches capture off and on at once, and each switch of the rules sends the rules whole", async () => {
    const { engine, user } = await renderPage();
    const capture = await page().findByRole("checkbox", {
      name: "Take over downloads that a browser begins",
    });
    expect(capture).toBeChecked();

    await user.click(capture);
    await waitFor(() => {
      expect(capture).not.toBeChecked();
    });
    // The second switch is the opt-in one, and says so in its name and its note.
    const local = page().getByRole("checkbox", {
      name: "Also from this computer and the local network (opt-in)",
    });
    expect(local).not.toBeChecked();
    expect(local).toHaveAccessibleDescription(/as if you had answered yes/u);
    await user.click(local);
    await waitFor(() => {
      expect(local).toBeChecked();
    });
    await user.click(page().getByRole("checkbox", { name: "Also from private windows" }));
    await waitFor(() => {
      expect(engine.settings.browser?.rules.private_windows).toBe(true);
    });

    expect(settingsSent(engine)).toEqual([
      { browser: { enabled: false } },
      { browser: { rules: { ...NO_RULES, local_network: true } } },
      { browser: { rules: { ...NO_RULES, local_network: true, private_windows: true } } },
    ]);
  });

  it("saves the typed rules with their button, and says what the engine refused and what was not sent", async () => {
    const { engine, user } = await renderPage();
    const endings = await page().findByRole("textbox", { name: "Endings of file names" });
    await user.type(endings, ".ZIP iso zip");
    await user.type(page().getByRole("textbox", { name: "Smallest file taken, in MiB" }), "1,5");
    await user.type(
      page().getByRole("textbox", { name: "Sites whose downloads stay with the browser" }),
      "Example.org  files.example.net",
    );
    await user.click(page().getByRole("button", { name: "Save the rules" }));

    await waitFor(() => {
      expect(page().getByText("Saved.")).toBeInTheDocument();
    });
    expect(settingsSent(engine)).toEqual([
      {
        browser: {
          rules: {
            ...NO_RULES,
            file_types: ["zip", "iso"],
            excluded_sites: ["example.org", "files.example.net"],
            min_size: 1572864,
          },
        },
      },
    ]);
    expect(
      page().getByText("Smaller files stay with the browser: below 1.5 MiB."),
    ).toBeInTheDocument();

    // A size that is no number is not sent; an ending the engine refuses is said as it said it.
    const size = page().getByRole("textbox", { name: "Smallest file taken, in MiB" });
    await user.clear(size);
    await user.type(size, "a lot");
    await user.click(page().getByRole("button", { name: "Save the rules" }));
    expect(await page().findByRole("alert")).toHaveTextContent("not a number of MiB");
    expect(settingsSent(engine)).toHaveLength(1);
    await user.clear(size);
    await user.type(endings, " t-a-r");
    await user.click(page().getByRole("button", { name: "Save the rules" }));
    await waitFor(() => {
      expect(page().getByRole("alert")).toHaveTextContent("which is no ending of a file name");
    });
    expect(settingsSent(engine)).toHaveLength(2);
  });

  it("registers the bridge with a browser that is there, says it, and removes it again", async () => {
    const { engine, user } = await renderPage();

    const edge = within(await page().findByRole("group", { name: "Microsoft Edge" }));
    expect(
      edge.getByText("Not registered: the extension cannot reach this program."),
    ).toBeInTheDocument();
    // A browser that is not there is said so, and offers nothing.
    expect(browser("Google Chrome").getByText("Not found on this computer.")).toBeInTheDocument();
    expect(browser("Google Chrome").queryByRole("button")).not.toBeInTheDocument();
    expect(page().getByText(/The bridge the browsers start: C:\\Programs/u)).toBeInTheDocument();
    expect(
      page().getByText(
        /load the folder named for your browser in C:\\Programs\\Packetloom\\extensions/u,
      ),
    ).toBeInTheDocument();

    await user.click(edge.getByRole("button", { name: "Register with Microsoft Edge" }));
    await waitFor(() => {
      expect(
        edge.getByText("Registered: the extension can reach this program."),
      ).toBeInTheDocument();
    });
    expect(registration().getByRole("status")).toHaveTextContent("Registered with Microsoft Edge.");
    expect(engine.browsersRegistered.has("edge")).toBe(true);
    expect(
      edge.queryByRole("button", { name: "Register with Microsoft Edge" }),
    ).not.toBeInTheDocument();

    await user.click(edge.getByRole("button", { name: "Remove from Microsoft Edge" }));
    await waitFor(() => {
      expect(edge.getByText(/^Not registered/u)).toBeInTheDocument();
    });
    expect(registration().getByRole("status")).toHaveTextContent("Removed from Microsoft Edge.");
    expect(engine.browsersRegistered.size).toBe(0);
  });

  it("says Chrome and Brave together where the two read one key, after a registration and a removal by either", async () => {
    const engine = new FakeEngine();
    engine.braveReadsChrome = true;
    engine.browsersThere.add("chrome");
    engine.browsersThere.add("brave");
    const { user } = await renderPage(engine);

    const chrome = within(await page().findByRole("group", { name: "Google Chrome" }));
    const brave = browser("Brave");
    // The note on the one key stands under both.
    for (const group of [chrome, brave]) {
      expect(group.getByText(/the two are registered and removed together/u)).toBeInTheDocument();
    }

    await user.click(brave.getByRole("button", { name: "Register with Brave" }));
    await waitFor(() => {
      expect(brave.getByText(/^Registered:/u)).toBeInTheDocument();
    });
    expect(chrome.getByText(/^Registered:/u)).toBeInTheDocument();
    expect(chrome.getByRole("button", { name: "Remove from Google Chrome" })).toBeInTheDocument();
    expect(engine.browsersRegistered).toEqual(new Set(["chrome"]));

    await user.click(chrome.getByRole("button", { name: "Remove from Google Chrome" }));
    await waitFor(() => {
      expect(chrome.getByText(/^Not registered:/u)).toBeInTheDocument();
    });
    expect(brave.getByText(/^Not registered:/u)).toBeInTheDocument();
    expect(brave.getByRole("button", { name: "Register with Brave" })).toBeInTheDocument();
    expect(engine.browsersRegistered.size).toBe(0);
  });

  it("registers Brave where Chrome is not installed, and says the registration in Chrome's group with its button to remove", async () => {
    const engine = new FakeEngine();
    engine.braveReadsChrome = true;
    engine.browsersThere.add("brave");
    const { user } = await renderPage(engine);

    const chrome = within(await page().findByRole("group", { name: "Google Chrome" }));
    const brave = browser("Brave");
    expect(chrome.getByText("Not found on this computer.")).toBeInTheDocument();
    expect(chrome.queryByRole("button")).not.toBeInTheDocument();

    await user.click(brave.getByRole("button", { name: "Register with Brave" }));
    await waitFor(() => {
      expect(brave.getByText(/^Registered:/u)).toBeInTheDocument();
    });
    expect(
      chrome.getByText("Registered, though this browser is not found on this computer."),
    ).toBeInTheDocument();
    expect(
      chrome.queryByRole("button", { name: "Register with Google Chrome" }),
    ).not.toBeInTheDocument();

    // Removed from either group: both say it, and Chrome's offers nothing again.
    await user.click(chrome.getByRole("button", { name: "Remove from Google Chrome" }));
    await waitFor(() => {
      expect(chrome.getByText("Not found on this computer.")).toBeInTheDocument();
    });
    expect(chrome.queryByRole("button")).not.toBeInTheDocument();
    expect(brave.getByText(/^Not registered:/u)).toBeInTheDocument();
    expect(registration().getByRole("status")).toHaveTextContent("Removed from Google Chrome.");
  });

  it("shows another copy's registration with what it names, which can be taken over or removed", async () => {
    const engine = new FakeEngine();
    engine.browsersThere.add("brave");
    engine.browsersOfAnother.set("brave", "D:\\Old\\browsers\\brave.json");
    const { user } = await renderPage(engine);

    const brave = within(await page().findByRole("group", { name: "Brave" }));
    expect(
      brave.getByText(/another copy of this program.*D:\\Old\\browsers\\brave\.json/u),
    ).toBeInTheDocument();
    await user.click(brave.getByRole("button", { name: "Register with Brave" }));
    await waitFor(() => {
      expect(brave.getByText(/^Registered:/u)).toBeInTheDocument();
    });
    expect(engine.browsersOfAnother.size).toBe(0);
  });

  it("says why a registration was refused, and that no browser can be registered without the bridge", async () => {
    const engine = new FakeEngine();
    engine.bridgeFound = false;
    await renderPage(engine);

    expect(await page().findByRole("alert")).toHaveTextContent(
      "The bridge is not where it belongs, beside this program",
    );
    expect(
      within(page().getByRole("group", { name: "Microsoft Edge" })).queryByRole("button"),
    ).not.toBeInTheDocument();
  });

  it("says that an engine without a bridge registers with no browser, and that one without the capability takes nothing", async () => {
    const withoutBridge = new FakeEngine();
    withoutBridge.bridge = null;
    await renderPage(withoutBridge);
    expect(await page().findByText(/registers with no browser/u)).toBeInTheDocument();
    expect(page().queryByRole("group", { name: "Microsoft Edge" })).not.toBeInTheDocument();
  });

  it("takes nothing from a browser on an engine that does not list the capability", async () => {
    const engine = new FakeEngine();
    engine.info = {
      ...engine.info,
      capabilities: engine.info.capabilities.filter((capability) => capability !== "browser"),
    };
    await renderPage(engine);
    expect(
      await page().findByText("This engine takes no downloads from a browser."),
    ).toBeInTheDocument();
    expect(engine.count("browsers.list")).toBe(0);
  });
});
