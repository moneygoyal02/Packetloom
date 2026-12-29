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
import { ITEMS_WINDOW } from "./PlaylistsPage";
import { SettingsDialog } from "./SettingsDialog";

// The Playlists page (Phase 8, subphase 8F; docs/phase-8-plan.md, section 4.9).

// Written in two parts, as every test of the interface writes an address: the interface's own
// sources name no remote address and no scheme (`cargo xtask check-architecture`).
const SECURE = "https" + "://";
const LIST = `${SECURE}media.example/playlist?list=PL-town-walks`;
const LONG = `${SECURE}media.example/playlist?list=PL-long`;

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
      shown="playlists"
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

/** An engine with yt-dlp found and the Media page's words acknowledged. */
function engineReady(): FakeEngine {
  const engine = new FakeEngine();
  engine.toolsFound.set("yt_dlp", {
    found: true,
    path: "C:\\Tools\\yt-dlp.exe",
    version: "2026.12.12",
    source: "own",
    too_old: false,
  });
  engine.settings = {
    ...engine.settings,
    media: { js_runtime: "auto", playlist_policy: "best_file", acknowledged: 1_798_000_000_000 },
  };
  engine.toolLists(LIST, {
    title: "Town walks",
    creator: "Town Archive",
    entries: [
      {
        url: `${SECURE}media.example/watch?v=a`,
        title: "A walk through the old town (4K)",
        duration: 754,
      },
      { url: `${SECURE}media.example/watch?v=b`, title: "The harbour at dawn", duration: 421 },
      { url: `${SECURE}media.example/watch?v=c`, title: "Market day" },
    ],
  });
  return engine;
}

async function renderPage(engine = engineReady()) {
  const connection = new EngineConnection(engine, { name: "test", version: "1" });
  const store = createAppStore(connection);
  const records = new DownloadsData(connection, new ManualVisibility(true));
  render(<Harness store={store} connection={connection} records={records} />);
  await screen.findByRole("tab", { name: "Playlists" });
  return { engine, connection, store, user: userEvent.setup() };
}

function page() {
  return within(screen.getByRole("tabpanel"));
}

describe("the Playlists page", () => {
  it("says so on an engine without the media manager", async () => {
    const bare = new FakeEngine();
    bare.info = {
      ...bare.info,
      capabilities: bare.info.capabilities.filter((capability) => capability !== "media"),
    };
    await renderPage(bare);
    expect(page().getByText("This engine has no media manager.")).toBeInTheDocument();
  });

  it("asks for the acknowledgement of the Media page first", async () => {
    const unacknowledged = engineReady();
    unacknowledged.settings = {
      ...unacknowledged.settings,
      media: { js_runtime: "auto", playlist_policy: "best_file" },
    };
    await renderPage(unacknowledged);
    expect(
      page().getByText(/The words of the Media page are acknowledged first/),
    ).toBeInTheDocument();
    expect(page().queryByRole("radio")).not.toBeInTheDocument();
  });

  it("lists the playlists on record with their counts, the newest first, and the items of the one chosen", async () => {
    const engine = engineReady();
    engine.seedPlaylist(LIST);
    const { user } = await renderPage(engine);
    await waitFor(() => {
      expect(page().getByRole("button", { name: /Town walks/ })).toBeInTheDocument();
    });
    const chosen = page().getByRole("button", { name: /Town walks/ });
    expect(chosen).toHaveAttribute("aria-pressed", "true");
    expect(chosen).toHaveTextContent(
      "3 items: 3 selected, 0 completed, 0 queued, 0 failed or gone",
    );
    expect(page().getByRole("heading", { name: "Items of Town walks" })).toBeInTheDocument();
    const boxes = await page().findAllByRole("checkbox");
    expect(boxes.map((box) => box.getAttribute("aria-label"))).toEqual([
      "Select A walk through the old town (4K)",
      "Select The harbour at dawn",
      "Select Market day",
    ]);
    expect(boxes.every((box) => (box as HTMLInputElement).checked)).toBe(true);
    expect(page().getByText("12:34")).toBeInTheDocument();
    expect(page().getAllByText("New")).toHaveLength(3);

    // A box deselects its item, and the counts follow what the engine says.
    await user.click(page().getByRole("checkbox", { name: "Select Market day" }));
    await waitFor(() => {
      expect(page().getByRole("button", { name: /Town walks/ })).toHaveTextContent("2 selected");
    });
    expect(engine.requests.filter((request) => request.method === "media.playlist.select")).toEqual(
      [{ method: "media.playlist.select", params: { id: 1, positions: [2], selected: false } }],
    );
    await user.click(page().getByRole("button", { name: "Select none" }));
    await waitFor(() => {
      expect(page().getByRole("button", { name: /Town walks/ })).toHaveTextContent("0 selected");
    });
    await user.click(page().getByRole("button", { name: "Select all" }));
    await waitFor(() => {
      expect(page().getByRole("button", { name: /Town walks/ })).toHaveTextContent("3 selected");
    });
  });

  it("queues the selection through the engine's line, follows the items as they stand, refreshes and removes", async () => {
    const engine = engineReady();
    engine.seedPlaylist(LIST);
    const { user } = await renderPage(engine);
    await page().findByRole("button", { name: /Town walks/ });
    await user.click(await page().findByRole("checkbox", { name: "Select Market day" }));
    await user.click(page().getByRole("button", { name: "Queue the selection" }));
    await waitFor(() => {
      expect(page().getByRole("status")).toHaveTextContent(
        "The selection of Town walks is being queued.",
      );
    });
    expect(engine.linesAsked).toEqual([1]);
    // The counts and the rows are read in two requests on each word of the engine: each is
    // waited for by itself.
    await waitFor(() => {
      expect(page().getByRole("button", { name: /Town walks/ })).toHaveTextContent("2 queued");
    });
    await waitFor(() => {
      expect(page().getAllByText(/Queued \(download \d+\)/)).toHaveLength(2);
    });
    // The engine says an item is completed: the page follows.
    engine.playlistItemEnded(1, 0, "completed");
    await waitFor(() => {
      expect(page().getByRole("button", { name: /Town walks/ })).toHaveTextContent(
        "1 completed, 1 queued",
      );
    });
    await waitFor(() => {
      expect(page().getByText(/Completed \(download 1\)/)).toBeInTheDocument();
    });
    // An item that failed says why, in the words the engine put on record (Phase 11,
    // subphase 11D); a reason stands with a failure alone.
    engine.playlistItemEnded(1, 0, "failed", {
      code: "network",
      detail: "the host could not be reached",
    });
    await waitFor(() => {
      expect(page().getByText("network: the host could not be reached")).toBeInTheDocument();
    });
    expect(page().getByText(/Failed \(download 1\)/)).toBeInTheDocument();
    engine.playlistItemEnded(1, 0, "completed");
    await waitFor(() => {
      expect(page().queryByText(/network: the host/)).not.toBeInTheDocument();
    });
    expect(page().getByText(/Completed \(download 1\)/)).toBeInTheDocument();

    // Refreshed from the source: an entry that went is no longer listed, a new one is new.
    engine.toolLists(LIST, {
      title: "Town walks, revisited",
      entries: [
        { url: `${SECURE}media.example/watch?v=b`, title: "The harbour at dawn", duration: 421 },
        { url: `${SECURE}media.example/watch?v=d`, title: "The bridge at noon" },
      ],
    });
    await user.click(page().getByRole("button", { name: "Refresh from the source" }));
    await waitFor(() => {
      expect(page().getByRole("status")).toHaveTextContent(
        "Town walks was refreshed from its source.",
      );
    });
    // An entry that went is `unavailable` whatever it was, and keeps its download.
    await waitFor(() => {
      expect(page().getByRole("button", { name: /Town walks, revisited/ })).toHaveTextContent(
        "4 items: 3 selected, 0 completed, 1 queued, 2 failed or gone",
      );
    });
    await waitFor(() => {
      expect(page().getAllByText(/No longer listed/)).toHaveLength(2);
    });
    expect(page().getByText(/No longer listed \(download 1\)/)).toBeInTheDocument();
    expect(page().getByRole("checkbox", { name: "Select The bridge at noon" })).toBeChecked();

    // Removed: gone from the list, and nothing is shown of it.
    await user.click(page().getByRole("button", { name: "Remove the playlist" }));
    await waitFor(() => {
      expect(page().getByText("No playlist is on record.")).toBeInTheDocument();
    });
    expect(page().queryByRole("heading", { name: /Items of/ })).not.toBeInTheDocument();
  });

  it("shows the items of a long playlist a window at a time, and says what the engine refuses", async () => {
    const engine = engineReady();
    engine.toolLists(LONG, {
      title: "Long",
      entries: Array.from({ length: ITEMS_WINDOW + 2 }, (_, index) => ({
        url: `${SECURE}media.example/watch?v=long-${String(index + 1)}`,
        title: `Item ${String(index + 1)}`,
      })),
    });
    engine.seedPlaylist(LONG);
    const { user } = await renderPage(engine);
    await page().findByRole("button", { name: /Long/ });
    await waitFor(() => {
      expect(page().getByText("Items 1 to 500 of 502")).toBeInTheDocument();
    });
    expect(page().getAllByRole("checkbox")).toHaveLength(ITEMS_WINDOW);
    expect(page().getByRole("button", { name: "Earlier items" })).toBeDisabled();
    await user.click(page().getByRole("button", { name: "Later items" }));
    await waitFor(() => {
      expect(page().getByText("Items 501 to 502 of 502")).toBeInTheDocument();
    });
    expect(page().getAllByRole("checkbox")).toHaveLength(2);
    expect(page().getByRole("button", { name: "Later items" })).toBeDisabled();

    // The tool is gone: the line is refused, and the page says why.
    engine.toolsFound.delete("yt_dlp");
    await user.click(page().getByRole("button", { name: "Queue the selection" }));
    await waitFor(() => {
      expect(page().getByRole("alert")).toHaveTextContent(/Refused: yt-dlp is not installed/);
    });
    expect(engine.linesAsked).toEqual([]);
  });

  it("sends the policy at once", async () => {
    const { engine, user } = await renderPage();
    await page().findByText("No playlist is on record.");
    await user.click(page().getByRole("radio", { name: "Audio alone" }));
    await waitFor(() => {
      expect(engine.settings.media?.playlist_policy).toBe("audio_only");
    });
  });
});
