import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { App } from "./App";
import { HEADER_HEIGHT } from "./list/DownloadsTable";
import { ROW_HEIGHT } from "./list/DownloadRow";
import { createAppStore } from "./state/appStore";
import { FakeEngine } from "./test/fakeEngine";
import { FakeClipboard, pageData, untilRead as untilTheDownloadsAreRead } from "./test/pageData";
import { resolveTheme } from "./theme";

/** The list is given a height, since a test has no layout: its heads and ten rows. */
const LIST_HEIGHT = HEADER_HEIGHT + 10 * ROW_HEIGHT;

function renderApp(engine = new FakeEngine()) {
  // One session with the engine, as in the program: the handshake is made once.
  const { connection, visibility, downloads } = pageData(engine);
  const store = createAppStore(connection);
  const shell = {
    frontendReady: vi.fn(() => Promise.resolve()),
    reload: vi.fn(() => Promise.resolve()),
    // The system's dialog for a folder, closed without a choice unless a test says otherwise.
    pickFolder: vi.fn((): Promise<string | null> => Promise.resolve(null)),
  };
  const clipboard = new FakeClipboard();
  render(
    <App
      store={store}
      downloads={downloads}
      connection={connection}
      shell={shell}
      interfaceVersion="0.1.0"
      clipboard={clipboard}
      listHeight={LIST_HEIGHT}
    />,
  );
  return { engine, store, downloads, connection, visibility, shell, clipboard };
}

/** The line at the foot of the window. */
function statusBar() {
  return within(screen.getByRole("contentinfo"));
}

function pretendTheSystemPrefers(dark: boolean) {
  vi.stubGlobal(
    "matchMedia",
    vi.fn(() => ({ matches: dark, addEventListener: vi.fn(), removeEventListener: vi.fn() })),
  );
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("App", () => {
  it("says plainly that nothing is on record and how a download is added, and shows no sample data", async () => {
    renderApp();

    // Until the engine has answered, the page does not say that there is nothing; and an
    // answer that comes in a moment is not announced.
    expect(screen.queryByRole("heading", { name: "No downloads yet" })).not.toBeInTheDocument();
    expect(screen.queryByText("Reading the downloads.")).not.toBeInTheDocument();

    expect(await screen.findByRole("heading", { name: "No downloads yet" })).toBeInTheDocument();
    expect(screen.getByText(/To add a download, press Add/)).toBeInTheDocument();
    expect(screen.getByText(/Nothing is added before you say so/)).toBeInTheDocument();
    expect(screen.queryByText("Reading the downloads.")).not.toBeInTheDocument();
    // The list has its heads and no row: nothing stands in for a download.
    expect(screen.getAllByRole("row")).toHaveLength(1);
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
    await screen.findByText(/Engine: connected/);
  });

  it("reports the connection in the status bar and tells the shell when it is ready", async () => {
    const { shell } = renderApp();

    expect(screen.getByRole("status")).toHaveTextContent("Engine: connecting");
    await waitFor(() => {
      expect(screen.getByRole("status")).toHaveTextContent(
        "Engine: connected, version 9.9.9, protocol 1",
      );
    });
    await waitFor(() => {
      expect(shell.frontendReady).toHaveBeenCalled();
    });
  });

  it("shows why the engine is unavailable instead of pretending to work", async () => {
    const engine = new FakeEngine();
    engine.unreachable = true;
    renderApp(engine);

    await waitFor(() => {
      expect(screen.getByRole("status")).toHaveTextContent(
        "Engine: unavailable. the shell did not answer",
      );
    });
  });

  /** Opens the settings on their last page, which holds the diagnostics. */
  async function openTheAdvancedPage(): Promise<HTMLElement> {
    await userEvent.click(screen.getByRole("button", { name: "Settings" }));
    await userEvent.click(screen.getByRole("tab", { name: "Advanced" }));
    return screen.getByRole("region", { name: "Diagnostics" });
  }

  it("shows what the engine reported on the Advanced page of the settings", async () => {
    renderApp();
    await screen.findByText(/Engine: connected/);

    const panel = await openTheAdvancedPage();

    expect(within(panel).getByText("/data/dlm.sqlite3")).toBeInTheDocument();
    // The capabilities as the engine lists them: the queues, the limits, the scheduler and the
    // categories among them since Phase 6 (6B, 6C, 6D, 6E), the browser since Phase 7, the
    // session and the tools since Phase 8 (8B, 8C).
    expect(
      within(panel).getByText(
        "settings, downloads, queues, limits, scheduler, categories, browser, session, tools, media, jobs, snapshots",
      ),
    ).toBeInTheDocument();
    expect(within(panel).getByText("9.9.9")).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Advanced" })).toHaveAttribute("aria-selected", "true");
    // The list stays where it was, behind the dialog.
    expect(screen.getByRole("grid")).toBeInTheDocument();
  });

  /** The value the diagnostics panel shows beside a label. */
  function valueOf(panel: HTMLElement, label: string): string | null {
    const term = within(panel).queryByText(label, { selector: "dt" });
    return term?.nextElementSibling?.textContent ?? null;
  }

  async function openDiagnostics(engine: FakeEngine): Promise<HTMLElement> {
    renderApp(engine);
    await screen.findByText(/Engine: (connected|unavailable)/);
    return openTheAdvancedPage();
  }

  it("reports the download engine: that it is there, its mode, and whether sign-ins are kept", async () => {
    const panel = await openDiagnostics(new FakeEngine());

    expect(valueOf(panel, "Download engine")).toBe("A program of its own, running beside this one");
    expect(valueOf(panel, "Resource mode")).toBe("Balanced");
    expect(valueOf(panel, "Sign-ins of downloads")).toBe(
      "Stored on this computer, sealed for your user account",
    );
    // Its database was in order: nothing is said of one that was moved aside.
    expect(valueOf(panel, "Earlier database, moved aside")).toBeNull();
    expect(within(panel).queryByRole("note")).not.toBeInTheDocument();
  });

  it("shows the mode the engine says it is in, and not one of its own", async () => {
    const engine = new FakeEngine();
    engine.info = { ...engine.info, mode: "economy", credentials_kept: false };
    const panel = await openDiagnostics(engine);

    expect(valueOf(panel, "Resource mode")).toBe("Economy");
    expect(valueOf(panel, "Sign-ins of downloads")).toBe(
      "Not stored on this system: held in memory until the engine stops",
    );
  });

  it("does not invent a download engine for an engine that reports none", async () => {
    const engine = new FakeEngine();
    engine.info = {
      engine_version: "9.9.9",
      protocol: 1,
      capabilities: ["settings"],
      schema_version: 1,
      paths: engine.info.paths,
    };
    const panel = await openDiagnostics(engine);

    expect(valueOf(panel, "Capabilities")).toBe("settings");
    expect(valueOf(panel, "Download engine")).toBe("Runs no downloads");
    // What such an engine leaves out is left out here: no mode and no word on sign-ins.
    expect(valueOf(panel, "Resource mode")).toBeNull();
    expect(valueOf(panel, "Sign-ins of downloads")).toBeNull();
  });

  it("says where a database was moved to, when the engine moved one aside at its start", async () => {
    const engine = new FakeEngine();
    const aside = `${engine.info.paths.database_file}.damaged-1`;
    engine.info = { ...engine.info, database_moved_aside: aside };
    const panel = await openDiagnostics(engine);

    expect(valueOf(panel, "Earlier database, moved aside")).toBe(aside);
    expect(within(panel).getByRole("note")).toHaveTextContent(
      /could not read its database when it started.*Downloaded files are where they were/,
    );
  });

  it("says which copy was put in the database's place at this start, and where the database of before is", async () => {
    const engine = new FakeEngine();
    const snapshot = "/data/snapshots/snapshot-1796644800.sqlite3";
    const replaced = `${engine.info.paths.database_file}.replaced-1796731200`;
    engine.info = { ...engine.info, database_restored: { snapshot, replaced } };
    const panel = await openDiagnostics(engine);

    expect(valueOf(panel, "Copy put in the database's place at this start")).toBe(snapshot);
    expect(valueOf(panel, "Database of before, moved aside")).toBe(replaced);
    expect(within(panel).getByRole("note")).toHaveTextContent(
      /put a copy of the database in its place.*beside it, not deleted/,
    );
  });

  it("says why a copy asked for was not put in the database's place", async () => {
    const engine = new FakeEngine();
    const snapshot = "/data/snapshots/snapshot-1796644800.sqlite3";
    engine.info = {
      ...engine.info,
      database_restored: { snapshot, problem: "the snapshot is no longer there." },
    };
    const panel = await openDiagnostics(engine);

    expect(valueOf(panel, "Copy that was not put in the database's place")).toBe(snapshot);
    expect(valueOf(panel, "Copy put in the database's place at this start")).toBeNull();
    expect(within(panel).getByRole("note")).toHaveTextContent(
      "A copy was asked for at this start and was not put in the database's place: the snapshot is no longer there. The database is as it was.",
    );
  });

  it("offers to load the interface again, and asks the shell for it and nobody else", async () => {
    const { engine, downloads, shell } = renderApp();
    await screen.findByText(/Engine: connected/);
    await untilTheDownloadsAreRead(downloads);
    await openTheAdvancedPage();
    const asked = engine.requests.length;

    await userEvent.click(screen.getByRole("button", { name: "Load the interface again" }));

    expect(shell.reload).toHaveBeenCalledTimes(1);
    // The engine is not told: what it is doing goes on.
    expect(engine.requests.length).toBe(asked);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("offers it also when the engine could not be reached, and says why it failed if it does", async () => {
    const engine = new FakeEngine();
    engine.unreachable = true;
    const { shell } = renderApp(engine);
    shell.reload.mockRejectedValueOnce(new Error("the window is gone"));
    await screen.findByText(/Engine: unavailable/);
    await openTheAdvancedPage();

    await userEvent.click(screen.getByRole("button", { name: "Load the interface again" }));

    // The list behind the dialog says for itself that the engine is not there.
    const dialog = within(screen.getByRole("dialog", { name: "Settings" }));
    expect(await dialog.findByRole("alert")).toHaveTextContent(
      "The interface could not be loaded again. the window is gone",
    );
    // A second try that works takes the complaint away.
    await userEvent.click(screen.getByRole("button", { name: "Load the interface again" }));
    await waitFor(() => {
      expect(dialog.queryByRole("alert")).not.toBeInTheDocument();
    });
    expect(shell.reload).toHaveBeenCalledTimes(2);
  });

  it("changes the theme through the engine and applies what the engine confirmed", async () => {
    pretendTheSystemPrefers(false);
    const { engine } = renderApp();
    await screen.findByText(/Engine: connected/);
    expect(document.documentElement.dataset.theme).toBe("light");

    await userEvent.click(screen.getByRole("button", { name: "Settings" }));
    await userEvent.click(screen.getByRole("radio", { name: "Dark" }));

    await waitFor(() => {
      expect(document.documentElement.dataset.theme).toBe("dark");
    });
    expect(engine.settings.general.theme).toBe("dark");
    expect(screen.getByRole("radio", { name: "Dark" })).toBeChecked();
  });

  it("follows the system theme while the setting says so", async () => {
    pretendTheSystemPrefers(true);
    renderApp();

    await screen.findByText(/Engine: connected/);

    expect(document.documentElement.dataset.theme).toBe("dark");
  });
});

describe("the media manager in the window (Phase 8, subphase 8D)", () => {
  it("offers Add media where the engine serves the media manager, which opens the Media dialog, and not elsewhere", async () => {
    const user = userEvent.setup();
    const { downloads } = renderApp();
    await untilTheDownloadsAreRead(downloads);
    await user.click(screen.getByRole("button", { name: "Add media" }));
    const dialog = screen.getByRole("dialog", { name: "Add media" });
    // Not acknowledged yet: the words of the Media page stand in the dialog, with the keys on
    // their button, and the address waits.
    expect(within(dialog).getByRole("button", { name: "I understand" })).toHaveFocus();
    expect(within(dialog).getByRole("textbox", { name: "Address of the page" })).toBeDisabled();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Add media" })).not.toBeInTheDocument();
    });
  });

  it("offers no Add media on an engine without the media manager", async () => {
    const engine = new FakeEngine();
    engine.info = {
      ...engine.info,
      capabilities: engine.info.capabilities.filter((capability) => capability !== "media"),
    };
    const { downloads } = renderApp(engine);
    await untilTheDownloadsAreRead(downloads);
    expect(screen.getByRole("button", { name: "Add" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Add media" })).not.toBeInTheDocument();
  });

  it("shows the columns of the media in the list of the category Video, and not in the list of every category", async () => {
    const user = userEvent.setup();
    const engine = new FakeEngine();
    engine.seed(1, () => ({
      file_name: "old-town.mp4",
      category: 2,
      media: {
        title: "A walk through the old town (4K)",
        creator: "Town Archive",
        kind: "video",
        duration: 754,
        resolution: "640x360",
      },
    }));
    const { downloads } = renderApp(engine);
    await untilTheDownloadsAreRead(downloads);
    const heads = () =>
      within(screen.getAllByRole("row")[0] ?? screen.getByRole("grid"))
        .getAllByRole("columnheader")
        .map((head) => head.textContent);
    expect(heads()).not.toContain("Title");
    const views = within(screen.getByRole("navigation", { name: "Views" }));
    await user.selectOptions(views.getByRole("combobox", { name: "Category" }), "Video");
    await untilTheDownloadsAreRead(downloads);
    await waitFor(() => {
      expect(heads().slice(0, 5)).toEqual(["Name", "Title", "Creator", "Duration", "Resolution"]);
    });
    expect(
      screen.getByRole("gridcell", { name: "A walk through the old town (4K)" }),
    ).toBeInTheDocument();
    await user.selectOptions(views.getByRole("combobox", { name: "Category" }), "Every category");
    await waitFor(() => {
      expect(heads()).not.toContain("Title");
    });
  });
});

describe("the list in the window", () => {
  const states = ["completed", "completed", "paused", "stopped", "failed", "queued"] as const;

  function engineWithSix(): FakeEngine {
    const engine = new FakeEngine();
    engine.seed(states.length, (index) => ({
      file_name: `file-${String(index + 1)}.bin`,
      state: states[index] ?? "queued",
    }));
    return engine;
  }

  /** The names of the downloads in the rows of the list, in their order. */
  function namesInTheList(): (string | null)[] {
    return screen
      .getAllByRole("row")
      .slice(1)
      .map((row) => within(row).getAllByRole("gridcell")[0]?.textContent ?? null);
  }

  it("shows the downloads on record, the newest first, and the groups with their counts", async () => {
    const { downloads } = renderApp(engineWithSix());
    await untilTheDownloadsAreRead(downloads);

    const grid = screen.getByRole("grid", { name: "All downloads" });
    expect(grid).toHaveAttribute("aria-rowcount", "7");
    expect(namesInTheList()).toEqual([
      "file-6.bin",
      "file-5.bin",
      "file-4.bin",
      "file-3.bin",
      "file-2.bin",
      "file-1.bin",
    ]);
    const views = within(screen.getByRole("navigation", { name: "Views" }));
    expect(views.getAllByRole("button").map((button) => button.textContent)).toEqual([
      "All 6",
      "At work 0",
      "Waiting 1",
      "Paused 2",
      "Waits for you 0",
      "Failed 1",
      "Completed 2",
      // The groups of the queues (Phase 6, subphase 6F): the default queue, with what waits
      // and is at work; and the button that hides them.
      "Downloads 1",
      "Hide the queues",
    ]);
    expect(views.getByRole("button", { name: "All 6" })).toHaveAttribute("aria-current", "page");
  });

  it("shows one group when it is chosen, by asking the engine for the states of that group", async () => {
    const { engine, downloads } = renderApp(engineWithSix());
    await untilTheDownloadsAreRead(downloads);

    await userEvent.click(screen.getByRole("button", { name: "Paused 2" }));
    await untilTheDownloadsAreRead(downloads);

    expect(engine.requests.at(-1)).toMatchObject({
      method: "downloads.list",
      params: { states: ["paused", "stopped"] },
    });
    expect(screen.getByRole("grid", { name: "Paused downloads" })).toHaveAttribute(
      "aria-rowcount",
      "3",
    );
    expect(namesInTheList()).toEqual(["file-4.bin", "file-3.bin"]);
    expect(screen.getByRole("button", { name: "Paused 2" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(screen.getByRole("button", { name: "All 6" })).not.toHaveAttribute("aria-current");
  });

  it("has the commands for what is selected above the list, and keeps the selection while the settings are open", async () => {
    const { engine, downloads, clipboard } = renderApp(engineWithSix());
    await untilTheDownloadsAreRead(downloads);
    const toolbar = screen.getByRole("toolbar", { name: "Commands for downloads" });
    expect(screen.getByRole("log", { name: "What happened" })).toBeInTheDocument();

    // A row is selected, and its address copied: to the clipboard the window was given.
    const [first] = screen.getAllByRole("row").slice(1);
    if (first === undefined) {
      throw new Error("the list shows no row");
    }
    await userEvent.click(first);
    expect(screen.getByText("1 selected")).toBeInTheDocument();
    await userEvent.click(within(toolbar).getByRole("button", { name: "More" }));
    await userEvent.click(screen.getByRole("menuitem", { name: "Copy address" }));
    await waitFor(() => {
      expect(clipboard.written).toEqual([engine.row(6)?.url]);
    });

    await userEvent.click(screen.getByRole("button", { name: "Settings" }));
    await userEvent.click(screen.getByRole("tab", { name: "Advanced" }));
    await userEvent.click(screen.getByRole("button", { name: "Close" }));
    // What was selected is still selected when the settings are closed.
    expect(screen.getByText("1 selected")).toBeInTheDocument();
  });

  it("looks for what is typed into the search field, when the typing has paused", async () => {
    const { engine, downloads } = renderApp(engineWithSix());
    await untilTheDownloadsAreRead(downloads);

    await userEvent.type(screen.getByRole("searchbox", { name: "Search the downloads" }), "file-3");

    expect(await screen.findByText("1 found")).toBeInTheDocument();
    expect(namesInTheList()).toEqual(["file-3.bin"]);
    // One request for what was typed, and none for each letter of it.
    const texts = engine.requests
      .filter((request) => request.method === "downloads.list")
      .map((request) => (request.params as { text?: string }).text);
    expect(texts).toEqual([undefined, "file-3"]);
  });

  it("puts what the interface remembers of the sort and of the columns to the list before the list is read", async () => {
    const engine = engineWithSix();
    engine.settings = {
      ...engine.settings,
      interface: {
        columns: [
          { id: "address", width: 200, shown: true },
          { id: "name", width: 160, shown: true },
          { id: "speed", width: 100, shown: false },
        ],
        sort: "name",
        order: "ascending",
      },
    };
    const { downloads } = renderApp(engine);
    await untilTheDownloadsAreRead(downloads);

    const lists = engine.requests.filter((request) => request.method === "downloads.list");
    expect(lists).toHaveLength(1);
    expect(lists[0]?.params).toMatchObject({ sort: "name", order: "ascending" });
    expect(namesInTheList()[0]).toBe(engine.row(1)?.url);
    expect(screen.getAllByRole("columnheader").map((head) => head.textContent)).toEqual([
      "Address",
      "Name ▲",
      "Size",
      "Progress",
      "Time left",
      "State",
    ]);
    expect(screen.getByRole("columnheader", { name: "Address" })).toHaveStyle({ width: "200px" });
  });
});

describe("the status bar", () => {
  it("says nothing of the downloads until the engine has counted them", async () => {
    const engine = new FakeEngine();
    const held = engine.hold("downloads.counts");
    renderApp(engine);
    await screen.findByText(/Engine: connected/);
    await waitFor(() => {
      expect(held.waiting()).toBe(1);
    });

    expect(statusBar().queryByText(/at work/)).not.toBeInTheDocument();

    act(() => {
      held.end();
    });
    expect(await screen.findByText("0 at work, 0 waiting")).toBeInTheDocument();
  });

  it("says how many downloads are at work and how many wait, as the engine counts them", async () => {
    const engine = new FakeEngine();
    const states = [
      "downloading",
      "connecting",
      "queued",
      "queued",
      "queued",
      "completed",
    ] as const;
    engine.seed(states.length, (index) => ({ state: states[index] ?? "completed" }));
    const { downloads } = renderApp(engine);

    expect(await screen.findByText("2 at work, 3 waiting")).toBeInTheDocument();
    // One request counted them: the page added nothing up from rows of its own.
    await untilTheDownloadsAreRead(downloads);
    expect(engine.count("downloads.counts")).toBe(1);
  });

  it("follows the counts as downloads come and end", async () => {
    const engine = new FakeEngine();
    const { downloads } = renderApp(engine);
    await screen.findByText("0 at work, 0 waiting");
    await untilTheDownloadsAreRead(downloads);

    let added = 0;
    act(() => {
      added = engine.add({ state: "downloading" }).id;
      engine.add();
    });
    expect(await screen.findByText("1 at work, 1 waiting")).toBeInTheDocument();

    act(() => {
      engine.change(added, { state: "completed" });
    });
    expect(await screen.findByText("0 at work, 1 waiting")).toBeInTheDocument();
  });

  it("shows the rate the engine last sent while downloads are at work, and makes none up", async () => {
    const engine = new FakeEngine();
    engine.seed(2, () => ({ state: "downloading" }));
    renderApp(engine);
    await screen.findByText("2 at work, 0 waiting");
    // No message has arrived: there is no rate to show.
    expect(statusBar().queryByText(/\/s$/)).not.toBeInTheDocument();

    act(() => {
      engine.progress([
        [1, 4096, 1_048_576, 2],
        [2, 8192, 524_288, 1],
      ]);
    });
    expect(statusBar().getByText("1.5 MiB/s")).toBeInTheDocument();

    act(() => {
      engine.progress([[1, 8192, 3_145_728, 2]]);
    });
    expect(statusBar().getByText("3.0 MiB/s")).toBeInTheDocument();

    // Nothing is at work any more: the rate of a moment ago is not shown beside it.
    act(() => {
      engine.change(1, { state: "completed" });
      engine.change(2, { state: "paused" });
    });
    await screen.findByText("0 at work, 0 waiting");
    expect(statusBar().queryByText(/\/s$/)).not.toBeInTheDocument();
  });

  it("says that the downloads could not be counted, and why, in place of counts that may no longer hold", async () => {
    const engine = new FakeEngine();
    engine.seed(1, () => ({ state: "downloading" }));
    const { downloads } = renderApp(engine);
    await screen.findByText("1 at work, 0 waiting");
    await untilTheDownloadsAreRead(downloads);

    engine.failNext("downloads.counts", "internal", "internal error (reference 000007)");
    act(() => {
      engine.add();
    });
    expect(
      await screen.findByText("Downloads not counted. internal error (reference 000007)"),
    ).toBeInTheDocument();
    expect(statusBar().queryByText(/at work/)).not.toBeInTheDocument();

    // The next count that works is shown again.
    act(() => {
      engine.add();
    });
    expect(await screen.findByText("1 at work, 2 waiting")).toBeInTheDocument();
  });

  it("announces the state of the engine and not the counts, which change many times a minute", async () => {
    const engine = new FakeEngine();
    engine.seed(1, () => ({ state: "downloading" }));
    renderApp(engine);
    await screen.findByText("1 at work, 0 waiting");
    act(() => {
      engine.progress([[1, 4096, 2048, 1]]);
    });

    const status = screen.getByRole("status");
    expect(status.textContent).toBe("Engine: connected, version 9.9.9, protocol 1");
    expect(statusBar().getByText("2.0 KiB/s")).toBeInTheDocument();
  });

  it("has a name in the document, so that what stands in it can be told from what stands in the list", async () => {
    const engine = new FakeEngine();
    engine.seed(1, () => ({ state: "downloading" }));
    renderApp(engine);
    await screen.findByText("1 at work, 0 waiting");
    act(() => {
      engine.progress([[1, 4096, 2048, 1]]);
    });

    // The rate of the one download stands in its row as well.
    expect(screen.getAllByText("2.0 KiB/s")).toHaveLength(2);
    const bar = document.getElementById("status-bar");
    expect(bar).toBe(screen.getByRole("contentinfo"));
    expect([...(bar?.children ?? [])].map((part) => part.textContent)).toEqual([
      "1 at work, 0 waiting",
      "2.0 KiB/s",
      // The limit in force, with its button (Phase 6, subphase 6F).
      "Limit offSet a speed limit…",
      "Balanced mode",
      "Engine: connected, version 9.9.9, protocol 1",
    ]);
  });

  it("says which mode the engine is in, and follows a change of it", async () => {
    const engine = new FakeEngine();
    renderApp(engine);

    expect(await statusBar().findByText("Balanced mode")).toBeInTheDocument();

    // Another client changes the mode: it arrives with the settings, as every setting does.
    const ofTheEngine = engine.settings.engine;
    if (ofTheEngine === undefined) {
      throw new Error("the engine of the tests has the settings of an engine");
    }
    act(() => {
      engine.announceSettings({ ...engine.settings, engine: { ...ofTheEngine, mode: "economy" } });
    });
    expect(statusBar().getByText("Economy mode")).toBeInTheDocument();
    expect(statusBar().queryByText("Balanced mode")).not.toBeInTheDocument();
  });

  it("names no mode for an engine that has none", async () => {
    const engine = new FakeEngine();
    engine.settings = { general: engine.settings.general };
    engine.info = {
      engine_version: "9.9.9",
      protocol: 1,
      capabilities: ["settings"],
      schema_version: 1,
      paths: engine.info.paths,
    };
    renderApp(engine);
    await screen.findByText(/Engine: connected/);

    expect(statusBar().queryByText(/mode$/)).not.toBeInTheDocument();
  });

  it("asks for nothing while the page cannot be seen, and shows what is so when it is seen again", async () => {
    const engine = new FakeEngine();
    const { downloads, visibility } = renderApp(engine);
    await screen.findByText("0 at work, 0 waiting");
    await untilTheDownloadsAreRead(downloads);

    act(() => {
      visibility.set(false);
    });
    // The links a browser offers are followed whether the page can be seen or not (Phase 7,
    // subphase 7F): the shell brings the window to the front for them. Nothing else is.
    await waitFor(() => {
      expect(engine.following()).toEqual(["browser", "settings"]);
    });
    const asked = engine.requests.length;
    engine.add({ state: "downloading" });
    engine.add();
    expect(engine.requests.length).toBe(asked);

    act(() => {
      visibility.set(true);
    });
    expect(await screen.findByText("1 at work, 1 waiting")).toBeInTheDocument();
  });
});

describe("the limit in the status bar (Phase 6, subphase 6F)", () => {
  /** The requests of `settings.set`, as the engine received them. */
  function settingsSet(engine: FakeEngine): unknown[] {
    return engine.requests
      .filter((request) => request.method === "settings.set")
      .map((request) => request.params);
  }

  it("offers to set a limit where none was ever turned on, which opens the Connections page", async () => {
    renderApp();
    expect(await statusBar().findByText("Limit off")).toBeInTheDocument();

    await userEvent.click(statusBar().getByRole("button", { name: "Set a speed limit…" }));

    expect(screen.getByRole("dialog", { name: "Settings" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Connections" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(screen.getByRole("group", { name: "Speed limit for everything" })).toBeInTheDocument();
  });

  it("turns the user's limit off and remembers it, and turns it on again from what it remembered", async () => {
    const engine = new FakeEngine();
    const ofTheEngine = engine.settings.engine;
    if (ofTheEngine === undefined) {
      throw new Error("the engine of the tests has the settings of an engine");
    }
    engine.settings = {
      ...engine.settings,
      engine: { ...ofTheEngine, speed_limit: 2 * 1024 * 1024 },
    };
    renderApp(engine);
    expect(await statusBar().findByText("Limit 2.0 MiB/s")).toBeInTheDocument();

    await userEvent.click(statusBar().getByRole("button", { name: "Turn the speed limit off" }));

    expect(await statusBar().findByText("Limit off")).toBeInTheDocument();
    expect(settingsSet(engine)).toEqual([
      { interface: { limit_last: 2 * 1024 * 1024 }, engine: { clear: ["speed_limit"] } },
    ]);
    await userEvent.click(
      statusBar().getByRole("button", { name: "Turn the speed limit on again (2.0 MiB/s)" }),
    );
    expect(await statusBar().findByText("Limit 2.0 MiB/s")).toBeInTheDocument();
    expect(settingsSet(engine).at(-1)).toEqual({ engine: { speed_limit: 2 * 1024 * 1024 } });
  });

  it("says that a schedule holds the limit, by its name, and offers no button while it does", async () => {
    const engine = new FakeEngine();
    const { connection } = renderApp(engine);
    await statusBar().findByText("Limit off");
    await act(async () => {
      await connection.call("schedules.create", {
        name: "Nights",
        start: "00:00",
        recurrence: { kind: "daily" },
        queues: [1],
        on_start: { speed_limit: 4 * 1024 * 1024 },
      });
    });

    act(() => {
      engine.announceSettings({
        ...engine.settings,
        in_force: { schedule: 1, speed_limit: 4 * 1024 * 1024 },
      });
    });

    expect(
      await statusBar().findByText("Limit 4.0 MiB/s, held by the schedule Nights"),
    ).toBeInTheDocument();
    expect(statusBar().queryByRole("button")).not.toBeInTheDocument();
  });

  it("says why the engine refused to change the limit", async () => {
    const engine = new FakeEngine();
    renderApp(engine);
    await statusBar().findByText("Limit off");
    act(() => {
      engine.announceSettings({ ...engine.settings, interface: { limit_last: 65536 } });
    });
    engine.failNext("settings.set", "internal", "the database did not answer");

    await userEvent.click(
      await statusBar().findByRole("button", {
        name: "Turn the speed limit on again (64.0 KiB/s)",
      }),
    );

    expect(await statusBar().findByRole("alert")).toHaveTextContent(
      "The limit could not be changed. the database did not answer",
    );
  });
});

describe("a page on an engine without the capabilities of Phase 6", () => {
  function engineOfPhase5B(): FakeEngine {
    const engine = new FakeEngine();
    engine.info = { ...engine.info, capabilities: ["settings", "downloads"] };
    for (const method of ["queues.list", "categories.list", "schedules.list"] as const) {
      engine.notServed.add(method);
    }
    return engine;
  }

  it("shows no groups of the queues, no filter by category and no limit, and says on each page that the engine does not serve it", async () => {
    const engine = engineOfPhase5B();
    engine.seed(1);
    const { downloads } = renderApp(engine);
    await untilTheDownloadsAreRead(downloads);
    await waitFor(() => {
      expect(downloads.queues.state.getState().phase).toBe("not_served");
    });

    const views = within(screen.getByRole("navigation", { name: "Views" }));
    expect(views.queryByRole("region", { name: "Queues" })).not.toBeInTheDocument();
    expect(views.queryByRole("combobox", { name: "Category" })).not.toBeInTheDocument();
    expect(statusBar().queryByText(/^Limit/)).not.toBeInTheDocument();
    // The commands of the queues say that the engine serves none.
    await userEvent.click(screen.getByRole("button", { name: "More" }));
    expect(screen.getByRole("menuitem", { name: "Move to queue…" })).toHaveAccessibleDescription(
      "This engine serves no queues.",
    );
    await userEvent.keyboard("{Escape}");

    await userEvent.click(screen.getByRole("button", { name: "Settings" }));
    for (const [page, said] of [
      ["Queues", "This engine serves no queues."],
      ["Schedules", "This engine serves no schedules."],
      ["Categories", "This engine serves no categories."],
      ["Connections", "This engine serves no speed limits."],
    ] as const) {
      await userEvent.click(screen.getByRole("tab", { name: page }));
      expect(within(screen.getByRole("tabpanel")).getByText(said)).toBeInTheDocument();
    }
  });
});

describe("resolveTheme", () => {
  it("uses the explicit choice, and the system only when asked to", () => {
    expect(resolveTheme("light", true)).toBe("light");
    expect(resolveTheme("dark", false)).toBe("dark");
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
  });
});
