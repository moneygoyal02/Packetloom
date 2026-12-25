import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect } from "react";
import { describe, expect, it } from "vitest";
import { useStore } from "zustand";

import { EngineConnection } from "../bridge/engine";
import { createAppStore, type AppStore } from "../state/appStore";
import { DownloadsData } from "../state/downloadsData";
import { ManualVisibility } from "../state/visibility";
import { FakeEngine } from "../test/fakeEngine";
import { SettingsDialog } from "./SettingsDialog";

// The Media page (Phase 8, subphase 8C; docs/phase-8-plan.md, sections 2.13 and 4.4).

// Written in two parts, as every test of the interface writes an address: the interface's own
// sources name no remote address and no scheme (`cargo xtask check-architecture`).
const PLAIN = "http" + "://";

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
      shown="media"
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
  await screen.findByRole("tab", { name: "Media" });
  return { engine, store, user: userEvent.setup() };
}

function page() {
  return within(screen.getByRole("tabpanel"));
}

function tool(name: string) {
  return within(page().getByRole("group", { name }));
}

function settingsSent(engine: FakeEngine): unknown[] {
  return engine.requests
    .filter((request) => request.method === "settings.set")
    .map((request) => request.params);
}

describe("the Media page", () => {
  it("shows the acknowledgement until it is given, and records it by the engine's clock", async () => {
    const { engine, user } = await renderPage();
    const words = page().getByRole("region", { name: "What the media features are for" });
    expect(words).toHaveTextContent("Packetloom does not check rights and cannot");
    await user.click(within(words).getByRole("button", { name: "I understand" }));
    await waitFor(() => {
      expect(settingsSent(engine)).toEqual([{ media: { acknowledged: true } }]);
    });
    await waitFor(() => {
      expect(within(words).queryByRole("button", { name: "I understand" })).toBeNull();
    });
    expect(words).toHaveTextContent(/Acknowledged on /u);
    expect(engine.settings.media?.acknowledged).toBeTypeOf("number");
  });

  it("lists the jobs of FFmpeg with a cancel for each at work, follows them, and says that FFmpeg and FFprobe share a folder (Phase 9, subphase 9C)", async () => {
    const { engine, user } = await renderPage();
    engine.add({ state: "completed", media: { kind: "video", title: "Film" } });
    const jobs = page().getByRole("region", { name: "Jobs" });
    await waitFor(() => {
      expect(jobs).toHaveTextContent("No job is queued or running, and none has ended yet.");
    });
    // A job queued by the engine: listed at work, with its cancel; run on, its percentage.
    const queued = engine.answers["media.convert"]?.({
      download: 1,
      operation: "remux",
      container: "mkv",
    });
    expect(queued).toMatchObject({ id: 1, state: "queued" });
    await waitFor(() => {
      expect(jobs).toHaveTextContent("Remux, waiting · download 1");
    });
    act(() => {
      engine.jobRuns(1, 42);
    });
    await waitFor(() => {
      expect(jobs).toHaveTextContent("Remux, running · download 1 · 42 %");
    });
    await user.click(within(jobs).getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(jobs).toHaveTextContent("Job 1 was cancelled.");
    });
    expect(jobs).toHaveTextContent("Remux, cancelled · download 1");
    expect(within(jobs).queryByRole("button", { name: "Cancel" })).toBeNull();
    // One that ended well shows its output, one that failed its reason.
    const second = engine.answers["media.convert"]?.({ download: 1, operation: "extract_audio" });
    expect(second).toMatchObject({ id: 2 });
    act(() => {
      engine.jobEnds(2, { output: "film.m4a" });
    });
    await waitFor(() => {
      expect(jobs).toHaveTextContent("Remux, completed · download 1 → film.m4a");
    });
    const third = engine.answers["media.convert"]?.({ download: 1, operation: "split_chapters" });
    expect(third).toMatchObject({ id: 3 });
    act(() => {
      engine.jobEnds(3, { error: "ffmpeg ended with code 1" });
    });
    await waitFor(() => {
      expect(jobs).toHaveTextContent("Split, failed · download 1 Failed: ffmpeg ended with code 1");
    });
    // FFmpeg and FFprobe share one folder: each says so beside its pin.
    expect(page().getByRole("group", { name: "FFmpeg" })).toHaveTextContent(
      "removing it removes FFprobe with it",
    );
    expect(page().getByRole("group", { name: "FFprobe" })).toHaveTextContent(
      "removing it removes FFmpeg with it",
    );
  });

  it("sends the runtime and the policy as chosen", async () => {
    const { engine, user } = await renderPage();
    await user.selectOptions(
      page().getByRole("combobox", { name: "JavaScript runtime for yt-dlp" }),
      "node",
    );
    await user.selectOptions(
      page().getByRole("combobox", { name: "Playlists are queued as" }),
      "audio_only",
    );
    await waitFor(() => {
      expect(settingsSent(engine)).toEqual([
        { media: { js_runtime: "node" } },
        { media: { playlist_policy: "audio_only" } },
      ]);
    });
    expect(engine.settings.media).toEqual({ js_runtime: "node", playlist_policy: "audio_only" });
  });

  it("lists the four tools with their pins, and fetches one on the click, following the engine's events", async () => {
    const engine = new FakeEngine();
    engine.toolsFound.set("js_runtime", {
      found: true,
      path: "C:\\Program Files\\nodejs\\node.exe",
      version: "22.12.0",
      source: "path",
      runtime: "node",
      too_old: false,
    });
    const { user } = await renderPage(engine);
    await page().findByRole("group", { name: "yt-dlp" });
    expect(tool("yt-dlp").getByText("Not found.")).toBeInTheDocument();
    expect(tool("yt-dlp").getByText(/fetches version 2026\.12\.12/u)).toBeInTheDocument();
    expect(
      tool("JavaScript runtime").getByText("Version 22.12.0 (Node, found on your PATH)."),
    ).toBeInTheDocument();
    expect(tool("FFmpeg").getByText(/pinned for a later version/u)).toBeInTheDocument();
    expect(tool("FFmpeg").queryByRole("button", { name: /Install/u })).toBeNull();
    expect(page().getByText("The tools folder: /data/tools (0 B).")).toBeInTheDocument();

    await user.click(tool("yt-dlp").getByRole("button", { name: "Install 2026.12.12" }));
    await waitFor(() => {
      expect(page().getByRole("status", { name: "" })).toHaveTextContent(
        "yt-dlp was fetched and checked.",
      );
    });
    expect(
      tool("yt-dlp").getByText("Version 2026.12.12 (fetched by this program)."),
    ).toBeInTheDocument();
    expect(tool("yt-dlp").queryByRole("button", { name: "Install 2026.12.12" })).toBeNull();
    expect(engine.requests.filter((request) => request.method === "tools.install")).toEqual([
      { method: "tools.install", params: { tool: "yt_dlp" } },
    ]);
    // The page follows the tools: it was told the fetch's progress and the change.
    expect(engine.sent).toContain("tools.progress");
    expect(engine.sent).toContain("tools.changed");

    await user.click(tool("yt-dlp").getByRole("button", { name: "Remove 2026.12.12" }));
    await waitFor(() => {
      expect(tool("yt-dlp").getByText("Not found.")).toBeInTheDocument();
    });
  });

  it("names the user's own copy after the engine judged it, forgets it again, and says a refusal", async () => {
    const engine = new FakeEngine();
    engine.toolsNotAnswering.add("C:\\Tools\\broken\\yt-dlp.exe");
    const { user } = await renderPage(engine);
    await page().findByRole("group", { name: "yt-dlp" });
    const path = tool("yt-dlp").getByRole("textbox", {
      name: "Use my own copy of yt-dlp: its full path",
    });
    const use = tool("yt-dlp").getByRole("button", { name: "Use this copy" });
    expect(use).toBeDisabled();
    await user.type(path, "C:\\Tools\\broken\\yt-dlp.exe");
    await user.click(use);
    await waitFor(() => {
      expect(page().getByRole("alert")).toHaveTextContent(
        "yt-dlp: the program did not say its version: the program ended with code 2",
      );
    });
    await user.clear(path);
    await user.type(path, "C:\\Tools\\yt-dlp.exe");
    await user.click(tool("yt-dlp").getByRole("button", { name: "Use this copy" }));
    await waitFor(() => {
      expect(tool("yt-dlp").getByText("Version 2026.12.12 (your own copy).")).toBeInTheDocument();
    });
    expect(
      engine.requests
        .filter((request) => request.method === "tools.use_own")
        .map((request) => request.params),
    ).toEqual([
      { tool: "yt_dlp", path: "C:\\Tools\\broken\\yt-dlp.exe" },
      { tool: "yt_dlp", path: "C:\\Tools\\yt-dlp.exe" },
    ]);
    await user.click(tool("yt-dlp").getByRole("button", { name: "Forget my copy" }));
    await waitFor(() => {
      expect(tool("yt-dlp").getByText("Not found.")).toBeInTheDocument();
    });
    expect(engine.requests.at(-1)).toEqual({ method: "tools.use_own", params: { tool: "yt_dlp" } });
  });

  it("asks the release page for a newer version on the click and offers to install it", async () => {
    const engine = new FakeEngine();
    engine.latestReleases.set("yt_dlp", "2027.01.05");
    const { user } = await renderPage(engine);
    await page().findByRole("group", { name: "yt-dlp" });
    expect(engine.requests.some((request) => request.method === "tools.check")).toBe(false);
    await user.click(tool("yt-dlp").getByRole("button", { name: "Check for a newer version" }));
    const offer = await tool("yt-dlp").findByRole("button", { name: "Install 2027.01.05" });
    expect(tool("yt-dlp").getByText("A newer release is out: 2027.01.05.")).toBeInTheDocument();
    await user.click(offer);
    await waitFor(() => {
      expect(
        tool("yt-dlp").getByText("Version 2027.01.05 (fetched by this program)."),
      ).toBeInTheDocument();
    });
    expect(
      engine.requests
        .filter((request) => request.method === "tools.install")
        .map((request) => request.params),
    ).toEqual([{ tool: "yt_dlp", version: "2027.01.05" }]);
    // The pin is still offered: the fetched copy is not the pinned release.
    expect(tool("yt-dlp").getByRole("button", { name: "Install 2026.12.12" })).toBeInTheDocument();
  });

  it("says that the proxy's sign-in is never given to a tool, while such a proxy is set", async () => {
    const engine = new FakeEngine();
    engine.settings = {
      ...engine.settings,
      engine: {
        ...(engine.settings.engine ?? {
          mode: "balanced",
          changed_source: "start_over",
          history: { days: 30, entries: 10000 },
          snapshots: true,
          background: false,
        }),
        proxy: {
          kind: "named",
          address: `${PLAIN}proxy.example:3128`,
          exceptions: "",
          credentials_stored: true,
        },
      },
    };
    await renderPage(engine);
    expect(page().getByRole("note")).toHaveTextContent("never given to a tool");
  });

  it("says so on an engine without the tools", async () => {
    const engine = new FakeEngine();
    engine.info = {
      ...engine.info,
      capabilities: engine.info.capabilities.filter((capability) => capability !== "tools"),
    };
    await renderPage(engine);
    expect(page().getByText("This engine has no media manager.")).toBeInTheDocument();
    expect(engine.requests.some((request) => request.method === "tools.list")).toBe(false);
  });
});
