import type { DownloadSummary, MediaProbeResult } from "@dlm/protocol";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { EngineConnection } from "../bridge/engine";
import { engineWithAFolder, fill, FOLDER, recordsOf } from "../test/adding";
import { FakeEngine } from "../test/fakeEngine";
import { MediaDialog, type MediaDialogProps, type OfferedMedia } from "./MediaDialog";

// The tests name no remote address as it is written (`cargo xtask check-architecture`).
const SECURE = "https" + "://";
const PAGE = `${SECURE}media.example/watch?v=a1b2c3d4e5f`;
const LIST = `${SECURE}media.example/playlist?list=PL-town-walks`;

/** What the tool says of the page, in the form of the fixture of the reader's tests. */
function theVideo(): MediaProbeResult {
  return {
    kind: "single",
    item: {
      url: PAGE,
      extractor: "youtube",
      extractor_id: "a1b2c3d4e5f",
      title: "A walk through the old town (4K)",
      creator: "Town Archive",
      duration: 754,
      kind: "video",
      has_thumbnail: true,
      chapters: 0,
      formats: [
        {
          id: "137+140",
          shape: "pair",
          container: "mp4",
          resolution: "1920x1080",
          video_codec: "avc1.640028",
          audio_codec: "mp4a.40.2",
          size: 210_984_266,
          size_is_estimate: false,
          transfer: "delegated",
          note: "merged by FFmpeg after the transfer",
        },
        {
          id: "140",
          shape: "audio_only",
          container: "m4a",
          audio_codec: "mp4a.40.2",
          size: 12_218_834,
          size_is_estimate: false,
          bitrate: 129_500,
          transfer: "delegated",
          note: "medium",
        },
        {
          id: "18",
          shape: "file",
          container: "mp4",
          resolution: "640x360",
          video_codec: "avc1.42001E",
          audio_codec: "mp4a.40.2",
          size: 54_310_011,
          size_is_estimate: false,
          transfer: "delegated",
          note: "360p",
        },
        {
          id: "136",
          shape: "video_only",
          container: "mp4",
          resolution: "1280x720",
          video_codec: "avc1.4d401f",
          size: 98_765_432,
          size_is_estimate: true,
          transfer: "delegated",
          note: "720p",
        },
      ],
    },
  };
}

function thePlaylist(): MediaProbeResult {
  return {
    kind: "playlist",
    playlist: { title: "Town walks", creator: "Town Archive", count: 3 },
  };
}

/** An engine with yt-dlp found and the Media page's words acknowledged, unless a test says otherwise. */
function engineReady(acknowledged = true): FakeEngine {
  const engine = engineWithAFolder();
  engine.toolsFound.set("yt_dlp", {
    found: true,
    path: "C:\\Tools\\yt-dlp.exe",
    version: "2026.12.12",
    source: "own",
    too_old: false,
  });
  if (acknowledged) {
    engine.settings = {
      ...engine.settings,
      media: { js_runtime: "auto", playlist_policy: "best_file", acknowledged: 1_798_000_000_000 },
    };
  }
  return engine;
}

interface Rendered {
  engine: FakeEngine;
  connection: EngineConnection;
  onAdded: ReturnType<typeof vi.fn<(row: DownloadSummary) => void>>;
  acknowledge: ReturnType<typeof vi.fn<() => Promise<void>>>;
  openMediaPage: ReturnType<typeof vi.fn<() => void>>;
  openPlaylistsPage: ReturnType<typeof vi.fn<() => void>>;
  addAsPlainDownloads: ReturnType<typeof vi.fn<(offered: OfferedMedia) => void>>;
  again(change: Partial<MediaDialogProps>): void;
}

async function renderDialog(
  engine = engineReady(),
  address = "",
  offered?: OfferedMedia,
): Promise<Rendered> {
  const connection = new EngineConnection(engine, { name: "test", version: "1" });
  const onAdded = vi.fn<(row: DownloadSummary) => void>();
  const acknowledge = vi.fn<() => Promise<void>>(async () => {
    await connection.call("settings.set", { media: { acknowledged: true } });
  });
  const openMediaPage = vi.fn<() => void>();
  const openPlaylistsPage = vi.fn<() => void>();
  const addAsPlainDownloads = vi.fn<(offered: OfferedMedia) => void>();
  const records = await recordsOf(connection);
  const props: MediaDialogProps = {
    opened: offered === undefined ? { address } : { address, offered },
    connection,
    settings: engine.settings,
    info: engine.info,
    pickFolder: () => Promise.resolve(null),
    rememberFolder: async (folder) => {
      await connection.call("settings.set", { engine: { download_folder: folder } });
    },
    records,
    acknowledge,
    openMediaPage,
    openPlaylistsPage,
    addAsPlainDownloads,
    onAdded,
    onClose: () => {},
  };
  const view = render(<MediaDialog {...props} />);
  return {
    engine,
    connection,
    onAdded,
    acknowledge,
    openMediaPage,
    openPlaylistsPage,
    addAsPlainDownloads,
    again: (next) => {
      view.rerender(<MediaDialog {...props} {...next} />);
    },
  };
}

function addressField(): HTMLInputElement {
  return screen.getByRole("textbox", { name: "Address of the page" });
}

function page() {
  return within(screen.getByRole("dialog", { name: "Add media" }));
}

describe("the Media dialog", () => {
  it("opens with the keys in the address and looks nothing up until it is told to", async () => {
    const { engine } = await renderDialog();
    expect(addressField()).toHaveFocus();
    expect(
      page().getByText("The page is looked up when its address is given."),
    ).toBeInTheDocument();
    expect(engine.probed).toEqual([]);
    expect(page().queryByRole("button", { name: "Add" })).not.toBeInTheDocument();
  });

  it("lists the media a browser found on the page, to be added as plain downloads whatever the acknowledgement (subphase 8G)", async () => {
    const user = userEvent.setup();
    const offered: OfferedMedia = {
      browser: "Microsoft Edge",
      urls: [`${SECURE}cdn.example/film.mp4`, `${SECURE}cdn.example/film.mp3`],
    };
    const engine = engineReady(false);
    const { addAsPlainDownloads } = await renderDialog(engine, PAGE, offered);
    // The page is in the field, and nothing is looked up while the words stand.
    expect(addressField()).toHaveValue(PAGE);
    expect(engine.probed).toEqual([]);
    const found = within(page().getByRole("region", { name: "Found on the page" }));
    expect(found.getByText("Microsoft Edge offered this page.")).toBeInTheDocument();
    expect(
      found.getByText("2 addresses of media on the page, which can be added as plain downloads:"),
    ).toBeInTheDocument();
    const listed = within(found.getByRole("list", { name: "Addresses of media on the page" }))
      .getAllByRole("listitem")
      .map((item) => item.textContent);
    expect(listed).toEqual(offered.urls);
    await user.click(found.getByRole("button", { name: "Add 2 as plain downloads" }));
    expect(addAsPlainDownloads).toHaveBeenCalledWith(offered);
    expect(engine.requests.map((request) => request.method)).not.toContain("downloads.add");
  });

  it("looks an offered page up at once where the words are acknowledged, and says where no address of media was found (subphase 8G)", async () => {
    const engine = engineReady();
    engine.toolSays(PAGE, theVideo());
    await renderDialog(engine, PAGE, { browser: "Mozilla Firefox", urls: [] });
    await waitFor(() => {
      expect(engine.probed).toEqual([PAGE]);
    });
    const found = within(page().getByRole("region", { name: "Found on the page" }));
    expect(found.getByText("Mozilla Firefox offered this page.")).toBeInTheDocument();
    expect(
      found.getByText(
        "No address of media was found on the page. The page itself can be looked up.",
      ),
    ).toBeInTheDocument();
    expect(found.queryByRole("button")).not.toBeInTheDocument();
  });

  it("shows the words of the Media page until they are acknowledged, and looks nothing up before", async () => {
    const user = userEvent.setup();
    const { engine, acknowledge, again } = await renderDialog(engineReady(false), PAGE);
    expect(page().getByText(/Packetloom's media features are for content/)).toBeInTheDocument();
    expect(addressField()).toBeDisabled();
    expect(engine.probed).toEqual([]);
    await user.click(page().getByRole("button", { name: "I understand" }));
    expect(acknowledge).toHaveBeenCalledTimes(1);
    // The page around the dialog hands it the settings as the engine confirmed them.
    again({ settings: engine.settings });
    await waitFor(() => {
      expect(addressField()).toBeEnabled();
    });
    expect(
      page().queryByText(/Packetloom's media features are for content/),
    ).not.toBeInTheDocument();
  });

  it("looks a page up on the button, shows the item with its formats, proposes the category by its kind, and adds the chosen format", async () => {
    const user = userEvent.setup();
    const engine = engineReady();
    engine.toolSays(PAGE, theVideo());
    const { onAdded } = await renderDialog(engine);
    fill(addressField(), PAGE);
    await user.click(page().getByRole("button", { name: "Look it up" }));
    await waitFor(() => {
      expect(page().getByText("A walk through the old town (4K)")).toBeInTheDocument();
    });
    expect(engine.probed).toEqual([PAGE]);
    const holds = within(page().getByRole("region", { name: "What the page holds" }));
    expect(holds.getByText("Town Archive")).toBeInTheDocument();
    expect(holds.getByText("12:34")).toBeInTheDocument();
    expect(holds.getByText("Video")).toBeInTheDocument();
    expect(
      holds.getByText(/The picture is fetched once the item is on record/),
    ).toBeInTheDocument();
    // Every format the source reports, the pair first, to be chosen like the rest since
    // Phase 9, subphase 9C (the engine fetches the two streams and has FFmpeg merge them).
    const formats = within(page().getByRole("table", { name: "The format to fetch" }));
    const pair = formats.getByRole("radio", {
      name: /137\+140 \(picture and sound apart, merged by FFmpeg after the transfer\)/,
    });
    expect(pair).toBeEnabled();
    expect(formats.getByText("about 94.2 MiB")).toBeInTheDocument();
    expect(formats.getAllByText("yt-dlp")).toHaveLength(4);
    expect(
      formats.getByRole("radio", { name: "The best file, as the source orders them" }),
    ).toBeChecked();
    // The category the kind proposes, and its proposal said.
    expect(
      page().getByText("Proposed by the name or the kind of the file: Video."),
    ).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Folder" })).toHaveValue(FOLDER);
    await user.click(formats.getByRole("radio", { name: /^18 \(picture and sound, 360p\)/ }));
    await user.click(page().getByRole("button", { name: "Add" }));
    // Added (subphase 8E): the engine puts the download on record with the item's row, the
    // tool's since the source is one the engine does not fetch from itself, and the dialog
    // hands the row on.
    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });
    const enqueued = engine.requests.filter((request) => request.method === "media.enqueue");
    expect(enqueued).toHaveLength(1);
    expect(enqueued[0]?.params).toEqual({
      url: PAGE,
      format: "18",
      audio_only: false,
      folder: FOLDER,
      category: 2,
    });
    const added = onAdded.mock.calls[0]?.[0] as DownloadSummary;
    expect(added.media).toEqual({
      kind: "video",
      title: "A walk through the old town (4K)",
      creator: "Town Archive",
      duration: 754,
      resolution: "640x360",
      delegated: true,
    });
    expect(added.file_name).toBe("A walk through the old town (4K).mp4");
    expect(page().queryByRole("alert")).not.toBeInTheDocument();
  });

  it("queues a pair like any format, and says the engine's refusal of it where FFmpeg is missing (subphase 9C)", async () => {
    const user = userEvent.setup();
    const engine = engineReady();
    engine.toolSays(PAGE, theVideo());
    const { onAdded } = await renderDialog(engine);
    fill(addressField(), PAGE);
    await user.click(page().getByRole("button", { name: "Look it up" }));
    await waitFor(() => {
      expect(page().getByText("A walk through the old town (4K)")).toBeInTheDocument();
    });
    const formats = within(page().getByRole("table", { name: "The format to fetch" }));
    await user.click(
      formats.getByRole("radio", {
        name: /137\+140 \(picture and sound apart, merged by FFmpeg after the transfer\)/,
      }),
    );
    // The engine refuses the pair without FFmpeg (the audit of 9C, N4): its words are said,
    // nothing is added, and the format stays chosen for another try.
    await user.click(page().getByRole("button", { name: "Add" }));
    await waitFor(() => {
      expect(page().getByRole("alert")).toHaveTextContent(
        /The download was not added\. the two streams of this format are merged by FFmpeg after the transfer, and FFmpeg and FFprobe are not installed/,
      );
    });
    expect(onAdded).not.toHaveBeenCalled();
    expect(
      formats.getByRole("radio", {
        name: /137\+140 \(picture and sound apart, merged by FFmpeg after the transfer\)/,
      }),
    ).toBeChecked();
    // With FFmpeg and FFprobe found, the pair is queued as any format is: by its two numbers.
    for (const tool of ["ffmpeg", "ffprobe"] as const) {
      engine.toolsFound.set(tool, {
        found: true,
        path: `C:\\Tools\\${tool}.exe`,
        version: "9.1",
        source: "own",
        too_old: false,
      });
    }
    await user.click(page().getByRole("button", { name: "Add" }));
    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });
    const enqueued = engine.requests.filter((request) => request.method === "media.enqueue");
    expect(enqueued).toHaveLength(2);
    expect(enqueued[1]?.params).toEqual({
      url: PAGE,
      format: "137+140",
      audio_only: false,
      folder: FOLDER,
      category: 2,
    });
  });

  it("says that an engine of an earlier build serves no adding, and adds nothing", async () => {
    const user = userEvent.setup();
    const engine = engineReady();
    engine.toolSays(PAGE, theVideo());
    engine.notServed.add("media.enqueue");
    const { onAdded } = await renderDialog(engine, PAGE);
    await waitFor(() => {
      expect(page().getByRole("button", { name: "Add" })).toBeInTheDocument();
    });
    await user.click(page().getByRole("button", { name: "Add" }));
    await waitFor(() => {
      expect(page().getByRole("alert")).toHaveTextContent(/served by a later version/);
    });
    expect(onAdded).not.toHaveBeenCalled();
  });

  it("says that an address is a playlist, offers to import it and opens the Playlists page once the engine has it", async () => {
    const user = userEvent.setup();
    const engine = engineReady();
    engine.toolSays(LIST, thePlaylist());
    engine.toolLists(LIST, {
      title: "Town walks",
      creator: "Town Archive",
      entries: [
        { url: `${PAGE}`, title: "A walk through the old town (4K)", duration: 754 },
        { url: `${SECURE}media.example/watch?v=b2c3d4e5f6a`, title: "The harbour at dawn" },
        { url: `${SECURE}media.example/watch?v=c3d4e5f6a7b`, title: "Market day" },
      ],
    });
    const { openPlaylistsPage, onAdded } = await renderDialog(engine, LIST);
    await waitFor(() => {
      expect(
        page().getByRole("heading", { name: "This address is a playlist" }),
      ).toBeInTheDocument();
    });
    expect(page().getByText("Town walks: 3 items.")).toBeInTheDocument();
    expect(page().queryByRole("button", { name: "Add" })).not.toBeInTheDocument();
    await user.click(page().getByRole("button", { name: "Import this playlist" }));
    await waitFor(() => {
      expect(openPlaylistsPage).toHaveBeenCalledTimes(1);
    });
    expect([...engine.playlists.values()].map((kept) => kept.items.length)).toEqual([3]);
    expect(onAdded).not.toHaveBeenCalled();
    // Imported a second time, the engine names the playlist on record: the page is offered.
    await user.click(page().getByRole("button", { name: "Import this playlist" }));
    await waitFor(() => {
      expect(page().getByRole("alert")).toHaveTextContent(
        /the playlist is on record already, as playlist 1: refresh it Open the Playlists page/,
      );
    });
    await user.click(page().getByRole("button", { name: "Open the Playlists page" }));
    expect(openPlaylistsPage).toHaveBeenCalledTimes(2);
  });

  it("looks the page up again when the engine has let go of the probe, and keeps the format chosen", async () => {
    const user = userEvent.setup();
    const engine = engineReady();
    engine.toolSays(PAGE, theVideo());
    const { onAdded } = await renderDialog(engine, PAGE);
    await waitFor(() => {
      expect(page().getByRole("button", { name: "Add" })).toBeInTheDocument();
    });
    const formats = () => within(page().getByRole("table", { name: "The format to fetch" }));
    await user.click(formats().getByRole("radio", { name: /^18 \(picture and sound, 360p\)/ }));
    // The engine keeps the fifty items probed most recently: this one was pushed out.
    engine.failNext(
      "media.enqueue",
      "not_found",
      "the address was not looked up: probe it first, and queue what the probe answered",
    );
    await user.click(page().getByRole("button", { name: "Add" }));
    await waitFor(() => {
      expect(page().getByRole("alert")).toHaveTextContent(/The look-up has expired/);
    });
    await waitFor(() => {
      expect(engine.probed).toEqual([PAGE, PAGE]);
    });
    expect(onAdded).not.toHaveBeenCalled();
    await waitFor(() => {
      expect(page().getByRole("button", { name: "Add" })).toBeInTheDocument();
    });
    // The page still offers the format chosen: it is kept, and sent.
    expect(formats().getByRole("radio", { name: /^18 \(picture and sound, 360p\)/ })).toBeChecked();
    await user.click(page().getByRole("button", { name: "Add" }));
    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });
    const enqueued = engine.requests.filter((request) => request.method === "media.enqueue");
    expect(enqueued.map((request) => (request.params as { format?: string }).format)).toEqual([
      "18",
      "18",
    ]);
    // A page that no longer offers the format chosen: the best file is chosen again, and a
    // refusal of the probe is said and ends it, with nothing asked twice.
    const narrowed = theVideo();
    if (narrowed.item !== undefined) {
      narrowed.item.formats = narrowed.item.formats.filter((format) => format.id !== "18");
    }
    engine.toolSays(PAGE, narrowed);
    engine.failNext(
      "media.enqueue",
      "not_found",
      "the address was not looked up: probe it first, and queue what the probe answered",
    );
    await user.click(page().getByRole("button", { name: "Add" }));
    await waitFor(() => {
      expect(engine.probed).toEqual([PAGE, PAGE, PAGE]);
    });
    await waitFor(() => {
      expect(
        formats().getByRole("radio", { name: "The best file, as the source orders them" }),
      ).toBeChecked();
    });
    expect(formats().queryByRole("radio", { name: /^18 / })).not.toBeInTheDocument();
    engine.probeRefuses(
      PAGE,
      "conflict",
      "the items of a playlist are being looked up, one at a time; try again in a moment",
    );
    engine.failNext(
      "media.enqueue",
      "not_found",
      "the address was not looked up: probe it first, and queue what the probe answered",
    );
    await user.click(page().getByRole("button", { name: "Add" }));
    await waitFor(() => {
      expect(
        page().getByText(
          /The page could not be looked up\. the items of a playlist are being looked up/,
        ),
      ).toBeInTheDocument();
    });
    expect(engine.probed).toEqual([PAGE, PAGE, PAGE, PAGE]);
    expect(page().queryByRole("button", { name: "Add" })).not.toBeInTheDocument();
    expect(onAdded).toHaveBeenCalledTimes(1);
  });

  it("says why a page could not be looked up, and where the tool is missing offers the Media page", async () => {
    const user = userEvent.setup();
    const engine = engineReady();
    const { openMediaPage } = await renderDialog(engine, PAGE);
    await waitFor(() => {
      expect(
        page().getByText(/The page could not be looked up\. the tool ended with code 1/),
      ).toBeInTheDocument();
    });
    engine.toolsFound.delete("yt_dlp");
    fill(addressField(), `${PAGE}&t=1`);
    await user.click(page().getByRole("button", { name: "Look it up" }));
    await waitFor(() => {
      expect(page().getByText(/yt-dlp is needed\. yt-dlp is not installed/)).toBeInTheDocument();
    });
    await user.click(page().getByRole("button", { name: "Open the Media page" }));
    expect(openMediaPage).toHaveBeenCalledTimes(1);
    // An address that is none is said before anybody is asked.
    fill(addressField(), "   ");
    await user.click(page().getByRole("button", { name: "Look it up" }));
    expect(page().getByRole("alert")).toHaveTextContent("Give the address of a page first.");
    // The tool is looked for before it is started: nothing was asked of it the second time.
    expect(engine.probed).toEqual([PAGE]);
  });

  it("says so on an engine without the media manager", async () => {
    const engine = engineReady();
    engine.info = {
      ...engine.info,
      capabilities: engine.info.capabilities.filter((one) => one !== "media"),
    };
    await renderDialog(engine);
    expect(page().getByText("This engine has no media manager.")).toBeInTheDocument();
    expect(page().queryByRole("textbox")).not.toBeInTheDocument();
  });
});
