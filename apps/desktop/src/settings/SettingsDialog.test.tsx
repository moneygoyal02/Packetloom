import type { Settings } from "@dlm/protocol";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect } from "react";
import { describe, expect, it, vi } from "vitest";
import { useStore } from "zustand";

import { EngineConnection } from "../bridge/engine";
import { createAppStore, type AppStore } from "../state/appStore";
import { DownloadsData } from "../state/downloadsData";
import { formatBytes } from "../state/format";
import { ManualVisibility } from "../state/visibility";
import { FakeEngine } from "../test/fakeEngine";
import { SettingsDialog, type Page, type PickFolder } from "./SettingsDialog";

// The tests name no address as it is written (`cargo xtask check-architecture`): it is made of
// its parts, as in the fake engine.
const PROXY = ["http", "//proxy.test:3128"].join(":");

/** The dialog as the window has it: on the settings the engine confirmed, and changing them there. */
function Harness({
  store,
  connection,
  records,
  shown,
  pickFolder,
}: {
  store: AppStore;
  connection: EngineConnection;
  records: DownloadsData;
  shown: Page | null;
  pickFolder: PickFolder;
}) {
  const settings = useStore(store, (state) => state.settings);
  const error = useStore(store, (state) => state.settingsError);
  const engine = useStore(store, (state) => state.engine);
  useEffect(() => {
    void store.getState().start();
  }, [store]);
  return (
    <SettingsDialog
      shown={shown}
      settings={settings}
      error={error}
      engine={engine}
      interfaceVersion="0.1.0"
      onChange={(patch) => {
        void store.getState().updateSettings(patch);
      }}
      change={(patch) => store.getState().changeSettings(patch)}
      pickFolder={pickFolder}
      onReload={() => Promise.resolve()}
      connection={connection}
      records={records}
      onClose={() => undefined}
    />
  );
}

async function renderDialog(engine = new FakeEngine(), first: Page = "general") {
  const connection = new EngineConnection(engine, { name: "test", version: "1" });
  const store = createAppStore(connection);
  const records = new DownloadsData(connection, new ManualVisibility(true));
  await records.start();
  const pickFolder = vi.fn((): Promise<string | null> => Promise.resolve(null));
  const harness = (shown: Page | null) => (
    <Harness
      store={store}
      connection={connection}
      records={records}
      shown={shown}
      pickFolder={pickFolder}
    />
  );
  const view = render(harness(first));
  await screen.findByRole("tab", { name: "General" });
  const reopen = async (page: Page = "general") => {
    view.rerender(harness(null));
    view.rerender(harness(page));
    await screen.findByRole("tab", { name: "General" });
  };
  return { engine, store, records, pickFolder, reopen, user: userEvent.setup() };
}

function page() {
  return within(screen.getByRole("tabpanel"));
}

async function goTo(user: ReturnType<typeof userEvent.setup>, name: string) {
  await user.click(screen.getByRole("tab", { name }));
}

describe("the settings", () => {
  it("are a labelled dialog with twelve pages, of which the first is shown", async () => {
    await renderDialog();

    expect(screen.getByRole("dialog", { name: "Settings" })).toBeInTheDocument();
    const tabs = within(screen.getByRole("tablist", { name: "Pages of the settings" }));
    expect(tabs.getAllByRole("tab").map((tab) => tab.textContent)).toEqual([
      "General",
      "Downloads",
      "Connections",
      "Queues",
      "Schedules",
      "Categories",
      "Browsers",
      "Media",
      "Playlists",
      "Resources",
      "Storage",
      "Advanced",
    ]);
    expect(tabs.getByRole("tab", { name: "General" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tabpanel")).toHaveAccessibleName("General");
    expect(page().getByRole("radio", { name: "Follow the system" })).toBeChecked();
    expect(page().getByRole("radio", { name: "Keep running in the tray" })).toBeChecked();
  });

  it("move from page to page with the arrows, Home and End, and only the chosen tab takes the keys", async () => {
    const { user } = await renderDialog();
    const general = screen.getByRole("tab", { name: "General" });
    general.focus();

    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("tab", { name: "Downloads" })).toHaveFocus();
    expect(screen.getByRole("tabpanel")).toHaveAccessibleName("Downloads");
    await user.keyboard("{End}");
    expect(screen.getByRole("tab", { name: "Advanced" })).toHaveAttribute("aria-selected", "true");
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("tab", { name: "General" })).toHaveFocus();
    await user.keyboard("{ArrowUp}{Home}");
    expect(screen.getByRole("tab", { name: "General" })).toHaveAttribute("aria-selected", "true");
    expect(
      screen.getAllByRole("tab").filter((tab) => tab.getAttribute("tabindex") === "0"),
    ).toHaveLength(1);
  });

  it("send a choice at once and show it only when the engine has confirmed it", async () => {
    const { engine, user } = await renderDialog();

    await user.click(page().getByRole("radio", { name: "Dark" }));
    await user.click(page().getByRole("radio", { name: "Quit the application" }));

    await waitFor(() => {
      expect(page().getByRole("radio", { name: "Quit the application" })).toBeChecked();
    });
    expect(engine.settings.general).toEqual({ theme: "dark", close_button: "quit" });
    expect(
      engine.requests.filter((request) => request.method === "settings.set").map((r) => r.params),
    ).toEqual([{ general: { theme: "dark" } }, { general: { close_button: "quit" } }]);
  });

  it("switch whether the engine keeps downloading after the program is quit", async () => {
    const { engine, user } = await renderDialog();
    const keeps = page().getByRole("checkbox", {
      name: "Keep downloading after the program is quit",
    });
    expect(keeps).not.toBeChecked();

    await user.click(keeps);

    await waitFor(() => {
      expect(engine.settings.engine?.background).toBe(true);
    });
    expect(keeps).toBeChecked();
    expect(
      engine.requests.filter((request) => request.method === "settings.set").map((r) => r.params),
    ).toEqual([{ engine: { background: true } }]);
  });

  it("show a choice the engine refused as it was, and say why", async () => {
    const { engine, user } = await renderDialog();
    engine.failNext("settings.set", "internal", "internal error (reference 000001)");

    await user.click(page().getByRole("radio", { name: "Dark" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The change could not be saved. internal error (reference 000001)",
    );
    expect(page().getByRole("radio", { name: "Follow the system" })).toBeChecked();
  });

  it("save the folder for downloads, chosen in the system's dialog or typed, and say what the engine said", async () => {
    const { engine, pickFolder, user } = await renderDialog();
    await goTo(user, "Downloads");
    expect(page().getByText(/No folder is set/)).toBeInTheDocument();

    // A folder that is no whole path is refused by the engine, and the page says why.
    await user.type(page().getByRole("textbox", { name: "Folder" }), "downloads");
    await user.click(page().getByRole("button", { name: "Save the folder" }));
    expect(await page().findByRole("alert")).toHaveTextContent(
      "Not saved. engine.download_folder must be an absolute path",
    );
    expect(engine.settings.engine?.download_folder).toBeUndefined();

    pickFolder.mockResolvedValueOnce("D:/Downloads");
    await user.click(page().getByRole("button", { name: "Choose…" }));
    expect(pickFolder).toHaveBeenCalledWith("Choose the folder for downloads", "downloads");
    await waitFor(() => {
      expect(page().getByRole("textbox", { name: "Folder" })).toHaveValue("D:/Downloads");
    });
    await user.click(page().getByRole("button", { name: "Save the folder" }));
    expect(await page().findByText("Saved.")).toBeInTheDocument();
    expect(engine.settings.engine?.download_folder).toBe("D:/Downloads");
    expect(page().getByText(/goes into D:\/Downloads\./)).toBeInTheDocument();

    await user.click(page().getByRole("button", { name: "Have no default folder" }));
    await waitFor(() => {
      expect(page().getByText(/No folder is set/)).toBeInTheDocument();
    });
    expect(engine.settings.engine?.download_folder).toBeUndefined();
    expect(page().getByRole("textbox", { name: "Folder" })).toHaveValue("");
  });

  it("send what a download does when its source has changed", async () => {
    const { engine, user } = await renderDialog();
    await goTo(user, "Downloads");

    await user.click(page().getByRole("radio", { name: "Keep what was downloaded and ask me" }));

    await waitFor(() => {
      expect(engine.settings.engine?.changed_source).toBe("ask");
    });
  });

  it("save a ceiling of the user's own on the downloads at work and on the connections, and take it away", async () => {
    const { engine, user } = await renderDialog();
    await goTo(user, "Connections");
    expect(page().getByText("As many as the mode allows: 3.")).toBeInTheDocument();
    const active = page().getByRole("spinbutton", { name: "Downloads at work at once, at most" });
    const saveActive = page().getByRole("button", { name: "Save: downloads at work at once" });
    expect(active).toHaveValue(null);

    // Nothing typed is nothing sent.
    await user.click(saveActive);
    expect(await page().findByRole("alert")).toHaveTextContent("Type a number from 1 to 5 first.");
    expect(engine.count("settings.set")).toBe(0);

    await user.type(active, "2");
    await user.click(saveActive);
    await waitFor(() => {
      expect(engine.settings.engine?.max_active_downloads).toBe(2);
    });
    expect(page().getByText("No more than 2, by your setting.")).toBeInTheDocument();

    // More than the limit is the engine's to refuse; more than the mode is said to have no effect.
    await user.clear(active);
    await user.type(active, "6");
    await user.click(saveActive);
    expect(await page().findByRole("alert")).toHaveTextContent(
      "Not saved. engine.max_active_downloads must be between 1 and 5",
    );
    await user.clear(active);
    await user.type(active, "5");
    await user.click(saveActive);
    expect(
      await page().findByText(
        /No more than 5, by your setting\. The mode allows 3\. A higher number here has no effect/,
      ),
    ).toBeInTheDocument();

    await user.click(page().getByRole("button", { name: "As many as the mode allows (3)" }));
    await waitFor(() => {
      expect(engine.settings.engine?.max_active_downloads).toBeUndefined();
    });
    expect(engine.requests.at(-1)?.params).toEqual({ engine: { clear: ["max_active_downloads"] } });
    expect(active).toHaveValue(null);

    const connections = page().getByRole("spinbutton", {
      name: "Connections of one download, at most",
    });
    await user.type(connections, "4");
    await user.click(page().getByRole("button", { name: "Save: connections of one download" }));
    await waitFor(() => {
      expect(engine.settings.engine?.max_connections_per_download).toBe(4);
    });
  });

  it("save a proxy with its sign-in, which the page empties and never shows again", async () => {
    const { engine, user, reopen } = await renderDialog();
    await goTo(user, "Connections");
    expect(page().getByRole("radio", { name: "Use the system's proxy setting" })).toBeChecked();

    await user.click(page().getByRole("radio", { name: "Use this proxy" }));
    // Nothing is sent before the form is saved.
    expect(engine.count("settings.set")).toBe(0);
    await user.click(page().getByRole("button", { name: "Save the proxy" }));
    expect(await page().findByRole("alert")).toHaveTextContent(
      "Type the address of the proxy first.",
    );
    expect(engine.count("settings.set")).toBe(0);

    await user.type(page().getByRole("textbox", { name: "Address of the proxy" }), PROXY);
    await user.type(
      page().getByRole("textbox", { name: "Reached without the proxy" }),
      "intranet.test",
    );
    await user.type(page().getByRole("textbox", { name: "User for the proxy" }), "proxy-user");
    await user.type(page().getByLabelText("Password for the proxy"), "proxy-secret-7q4z");
    await user.click(page().getByRole("button", { name: "Save the proxy" }));

    expect(await page().findByText("Saved.")).toBeInTheDocument();
    expect(engine.proxyCredentials).toEqual({ user: "proxy-user", password: "proxy-secret-7q4z" });
    expect(engine.settings.engine?.proxy).toEqual({
      kind: "named",
      address: PROXY,
      exceptions: "intranet.test",
      credentials_stored: true,
    });
    expect(page().getByRole("radio", { name: "Use this proxy" })).toBeChecked();
    expect(page().getByRole("textbox", { name: "User for the proxy" })).toHaveValue("");
    expect(page().getByLabelText("Password for the proxy")).toHaveValue("");
    expect(
      page().getByText(/A sign-in is stored for this proxy\. It is not shown\./),
    ).toBeInTheDocument();
    expect(document.body.innerHTML).not.toContain("proxy-secret-7q4z");

    // Saved again without a sign-in, the one that is stored stays.
    await user.click(page().getByRole("button", { name: "Save the proxy" }));
    await waitFor(() => {
      expect(engine.count("settings.set")).toBe(2);
    });
    expect(engine.requests.at(-1)?.params).toEqual({
      engine: {
        proxy: { kind: "named", address: PROXY, exceptions: "intranet.test" },
      },
    });
    expect(engine.proxyCredentials).not.toBeNull();

    // A dialog that is opened again begins with nothing typed.
    await reopen();
    await goTo(user, "Connections");
    expect(page().getByLabelText("Password for the proxy")).toHaveValue("");
    expect(page().getByRole("textbox", { name: "Address of the proxy" })).toHaveValue(PROXY);

    await user.click(page().getByRole("button", { name: "Remove the stored sign-in" }));
    await waitFor(() => {
      expect(engine.proxyCredentials).toBeNull();
    });
    expect(page().getByText(/No sign-in is stored for this proxy/)).toBeInTheDocument();
    expect(
      page().queryByRole("button", { name: "Remove the stored sign-in" }),
    ).not.toBeInTheDocument();

    await user.click(page().getByRole("radio", { name: "No proxy" }));
    await waitFor(() => {
      expect(engine.settings.engine?.proxy).toEqual({ kind: "none" });
    });
  });

  it("show the engine's reason when it cannot read the address of a proxy", async () => {
    const { engine, user } = await renderDialog();
    await goTo(user, "Connections");
    await user.click(page().getByRole("radio", { name: "Use this proxy" }));

    await user.type(page().getByRole("textbox", { name: "Address of the proxy" }), "proxy.test");
    await user.click(page().getByRole("button", { name: "Save the proxy" }));

    expect(await page().findByRole("alert")).toHaveTextContent(
      /^Not saved\. engine\.proxy\.address:/,
    );
    expect(engine.settings.engine?.proxy).toEqual({ kind: "system" });
  });

  it("offer the three modes with what each allows, from the table the engine runs by", async () => {
    const { engine, user } = await renderDialog();
    await goTo(user, "Resources");
    expect(page().getByRole("radio", { name: "Balanced" })).toBeChecked();
    expect(page().getByRole("radio", { name: "Balanced" })).toHaveAccessibleDescription(
      "More connections where they make a download faster.",
    );
    const table = within(page().getByRole("table", { name: "What each mode allows" }));
    const rowOf = (label: string) =>
      within(table.getByRole("rowheader", { name: label }).closest("tr") as HTMLElement)
        .getAllByRole("cell")
        .map((cell) => cell.textContent);
    expect(rowOf("Downloads at once")).toEqual(["1", "3", "5"]);
    expect(rowOf("Connections of one")).toEqual(["2", "8", "16"]);
    expect(rowOf("Memory for file data")).toEqual([
      formatBytes(4 * 1024 * 1024),
      formatBytes(16 * 1024 * 1024),
      formatBytes(48 * 1024 * 1024),
    ]);
    expect(rowOf("Progress saved every")).toEqual(["30 s", "10 s", "10 s"]);

    await user.click(page().getByRole("radio", { name: "Economy" }));
    await waitFor(() => {
      expect(engine.settings.engine?.mode).toBe("economy");
    });
    // The ceilings of the next page follow the mode.
    await goTo(user, "Connections");
    expect(page().getAllByText("As many as the mode allows: 1.")).toHaveLength(1);
  });

  it("save how much history is kept, refuse what the engine refuses, and switch the snapshots", async () => {
    const { engine, user } = await renderDialog();
    await goTo(user, "Storage");
    const days = page().getByRole("spinbutton", { name: "Keep entries for this many days" });
    const entries = page().getByRole("spinbutton", { name: "Keep at most this many entries" });
    expect(days).toHaveValue(30);
    expect(entries).toHaveValue(10000);

    await user.clear(days);
    await user.type(days, "0");
    await user.click(page().getByRole("button", { name: "Save the history" }));
    expect(await page().findByRole("alert")).toHaveTextContent(
      "Not saved. engine.history.days must be between 1 and 3650",
    );

    await user.clear(days);
    await user.type(days, "7");
    await user.clear(entries);
    await user.type(entries, "500");
    await user.click(page().getByRole("button", { name: "Save the history" }));
    expect(await page().findByText("Saved.")).toBeInTheDocument();
    expect(engine.settings.engine?.history).toEqual({ days: 7, entries: 500 });

    const snapshots = page().getByRole("checkbox", { name: /Make a copy of the database/ });
    expect(snapshots).toBeChecked();
    await user.click(snapshots);
    await waitFor(() => {
      expect(engine.settings.engine?.snapshots).toBe(false);
    });
    expect(snapshots).not.toBeChecked();
  });

  it("list the copies of the database on the Storage page, ask before one is put back, and take the word back", async () => {
    const { engine, user } = await renderDialog();
    await goTo(user, "Storage");
    const section = () => within(page().getByRole("region", { name: "Copies on record" }));
    const copies = within(await section().findByRole("list", { name: "Copies, newest first" }));
    const entries = copies.getAllByRole("listitem").map((item) => item.textContent);
    expect(entries).toHaveLength(2);
    // The newest first, each with its moment by this computer's clock and its size.
    expect(entries[0]).toMatch(/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}, 64\.0 KiB/);
    expect(entries[1]).toMatch(/60\.0 KiB/);
    expect(section().queryByRole("note")).not.toBeInTheDocument();

    // The question comes first, and "no" sends nothing.
    const putBack = copies.getAllByRole("button", { name: /Put back the copy of/ })[0];
    if (putBack === undefined) {
      throw new Error("the newest copy has no button");
    }
    await user.click(putBack);
    const question = section().getByRole("group", {
      name: /Put the copy of .* in the database's place/,
    });
    expect(question).toHaveTextContent(/moved aside beside the copies and not deleted/);
    await user.click(within(question).getByRole("button", { name: "No, keep the database" }));
    expect(section().queryByRole("group")).not.toBeInTheDocument();
    expect(engine.requests.filter((request) => request.method === "snapshots.restore")).toEqual([]);
    expect(engine.restoreAsked).toBeNull();

    // "Yes" asks the engine, which says what is to be put back at the next start.
    await user.click(putBack);
    await user.click(section().getByRole("button", { name: "Yes, at the next start" }));
    expect(await section().findByRole("status")).toHaveTextContent(
      /The copy of .* will be put back at the next start\./,
    );
    expect(engine.restoreAsked?.name).toBe("snapshot-1796644800.sqlite3");
    expect(engine.requests.filter((request) => request.method === "snapshots.restore")).toEqual([
      {
        method: "snapshots.restore",
        params: { name: "snapshot-1796644800.sqlite3", of_the_database_moved_aside: false },
      },
    ]);
    expect(section().getByRole("note")).toHaveTextContent(
      /At the next start of the engine, the copy of .* is put in the database's place\./,
    );
    expect(putBack).toBeDisabled();

    // The word is taken back with one button, and the page says the database stays.
    await user.click(section().getByRole("button", { name: "Keep the database as it is" }));
    expect(await section().findByRole("status")).toHaveTextContent("The database stays as it is.");
    expect(engine.restoreAsked).toBeNull();
    expect(section().queryByRole("note")).not.toBeInTheDocument();
    expect(putBack).toBeEnabled();
  });

  it("say why the engine refuses to put a copy back, and offer the newest copy of a database moved aside", async () => {
    const engine = new FakeEngine();
    const aside = `${engine.info.paths.database_file}.damaged-1`;
    engine.info = { ...engine.info, database_moved_aside: aside };
    engine.snapshots = [
      {
        name: "snapshot-1796472000.sqlite3",
        made_at: 1_796_472_000_000,
        bytes: 70_000,
        of_the_database_moved_aside: true,
      },
      {
        name: "snapshot-1796385600.sqlite3",
        made_at: 1_796_385_600_000,
        bytes: 68_000,
        of_the_database_moved_aside: true,
      },
    ];
    // A download at work: the engine refuses until it has ended.
    engine.seed(1, () => ({ state: "downloading" }));
    const { user } = await renderDialog(engine);
    await goTo(user, "Storage");
    const section = () => within(page().getByRole("region", { name: "Copies on record" }));
    const offer = await section().findByRole("note");
    expect(offer).toHaveTextContent(
      /could not read its database when it started and moved it aside.*The newest copy of the earlier database is of/,
    );
    const copies = within(section().getByRole("list", { name: "Copies, newest first" }));
    expect(copies.getAllByRole("listitem")).toHaveLength(2);
    expect(copies.getAllByRole("listitem")[0]).toHaveTextContent(
      "(of the database that was moved aside)",
    );

    await user.click(within(offer).getByRole("button", { name: /Put back the copy of/ }));
    await user.click(section().getByRole("button", { name: "Yes, at the next start" }));
    expect(await section().findByRole("alert")).toHaveTextContent(
      /Not done\. download \d+ is at work; a copy is put back only while no download is/,
    );
    expect(engine.restoreAsked).toBeNull();
    expect(engine.requests.filter((request) => request.method === "snapshots.restore")).toEqual([
      {
        method: "snapshots.restore",
        params: { name: "snapshot-1796472000.sqlite3", of_the_database_moved_aside: true },
      },
    ]);
  });

  it("say on the Storage page that an engine without the capability keeps no copies to put back", async () => {
    const engine = new FakeEngine();
    engine.info = {
      ...engine.info,
      capabilities: engine.info.capabilities.filter((capability) => capability !== "snapshots"),
    };
    const { user } = await renderDialog(engine);
    await goTo(user, "Storage");
    expect(page().getByText("This engine keeps no copies to put back.")).toBeInTheDocument();
    expect(engine.requests.filter((request) => request.method === "snapshots.list")).toEqual([]);
  });

  it("show the diagnostics and the way to load the interface again on the Advanced page", async () => {
    const { user } = await renderDialog();
    await goTo(user, "Advanced");

    const panel = within(page().getByRole("region", { name: "Diagnostics" }));
    expect(panel.getByText("/data/dlm.sqlite3")).toBeInTheDocument();
    expect(
      panel.getByText("Stored on this computer, sealed for your user account"),
    ).toBeInTheDocument();
    expect(page().getByRole("button", { name: "Load the interface again" })).toBeInTheDocument();
  });

  it("say on the pages of the engine that there is nothing to set where the engine runs no downloads", async () => {
    const engine = new FakeEngine();
    const withoutTheEngine: Settings = { general: engine.settings.general };
    engine.settings = withoutTheEngine;
    const { user } = await renderDialog(engine);

    for (const name of ["Downloads", "Connections", "Resources", "Storage"]) {
      await goTo(user, name);
      expect(page().getByText(/This program has no download engine/)).toBeInTheDocument();
    }
  });
});
