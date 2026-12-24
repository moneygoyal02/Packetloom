import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { App } from "./App";
import { HEADER_HEIGHT } from "./list/DownloadsTable";
import { ROW_HEIGHT } from "./list/DownloadRow";
import { createAppStore } from "./state/appStore";
import { addressOf, engineWithAFolder, fill, FOLDER } from "./test/adding";
import { FakeEngine } from "./test/fakeEngine";
import { FakeClipboard, pageData, untilRead } from "./test/pageData";

const LIST_HEIGHT = HEADER_HEIGHT + 10 * ROW_HEIGHT;

/** The window on an engine whose user has chosen a folder, with the list read once. */
async function renderApp(engine = engineWithAFolder()) {
  const { connection, downloads } = pageData(engine);
  const store = createAppStore(connection);
  const shell = {
    frontendReady: vi.fn(() => Promise.resolve()),
    reload: vi.fn(() => Promise.resolve()),
    pickFolder: vi.fn((): Promise<string | null> => Promise.resolve(null)),
  };
  render(
    <App
      store={store}
      downloads={downloads}
      connection={connection}
      shell={shell}
      interfaceVersion="0.1.0"
      clipboard={new FakeClipboard()}
      listHeight={LIST_HEIGHT}
    />,
  );
  await screen.findByText(/Engine: connected/);
  await untilRead(downloads);
  return { engine, store, downloads, shell };
}

/** The rows of the list that are in the document, without the row of the heads. */
function rows(): HTMLElement[] {
  return screen.getAllByRole("row").slice(1);
}

function grid(): HTMLElement {
  return screen.getByRole("grid");
}

/** A paste the user makes, as the document hands it to the page. */
function paste(into: Element, text: string): void {
  fireEvent.paste(into, { clipboardData: { getData: () => text } });
}

/** What is dragged, as the document holds it for the events of a drag. */
function dragged(data: Record<string, string>, files: File[] = []) {
  return {
    types: [...Object.keys(data), ...(files.length > 0 ? ["Files"] : [])],
    files,
    dropEffect: "none",
    getData: (type: string) => data[type] ?? "",
  };
}

function oneDialog() {
  return within(screen.getByRole("dialog", { name: "Add a download" }));
}

function manyDialog() {
  return within(screen.getByRole("dialog", { name: "Add many downloads" }));
}

/** The same dialogs, waited for: what a drop held is read before one of them opens. */
async function oneDialogOpened() {
  return within(await screen.findByRole("dialog", { name: "Add a download" }));
}

async function manyDialogOpened() {
  return within(await screen.findByRole("dialog", { name: "Add many downloads" }));
}

/** What was said to whoever listens and does not look. */
function saidLast(): string | null {
  return screen.getByRole("log").lastElementChild?.textContent ?? null;
}

/** The requests that put downloads on record, by their methods. */
function adds(engine: FakeEngine): string[] {
  return engine.requests
    .map((request) => request.method)
    .filter((method) => method === "downloads.add" || method === "downloads.add_batch");
}

describe("adding downloads through the window", () => {
  it("offers to add once an engine that runs downloads has answered, and adds one through its dialog", async () => {
    const user = userEvent.setup();
    const { engine } = await renderApp();

    await user.click(screen.getByRole("button", { name: "Add" }));
    fill(oneDialog().getByRole("textbox", { name: "Address" }), addressOf("a.zip"));
    await user.click(oneDialog().getByRole("button", { name: "Add download" }));

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    // The download is in the list, and it was said that it was added.
    await waitFor(() => {
      expect(rows()).toHaveLength(1);
    });
    expect(within(rows()[0] as HTMLElement).getByText("a.zip")).toBeInTheDocument();
    expect(saidLast()).toBe("Added a.zip.");
    expect(engine.row(1)).toMatchObject({
      url: addressOf("a.zip"),
      folder: FOLDER,
      state: "queued",
    });
    // Nothing was selected for the user.
    expect(rows()[0]).toHaveAttribute("aria-selected", "false");
  });

  it("offers nothing to add with for an engine that runs no downloads, and takes no paste and no drop for it", async () => {
    const engine = new FakeEngine();
    engine.settings = { general: engine.settings.general };
    engine.info = {
      engine_version: "9.9.9",
      protocol: 1,
      capabilities: ["settings"],
      schema_version: 1,
      paths: engine.info.paths,
    };
    await renderApp(engine);

    expect(screen.queryByRole("button", { name: "Add" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Add many" })).not.toBeInTheDocument();
    paste(grid(), addressOf("a.zip"));
    fireEvent.drop(grid(), { dataTransfer: dragged({ "text/plain": addressOf("a.zip") }) });
    await act(async () => {
      await Promise.resolve();
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("shows all downloads after one was added where the group that was shown, or a search, could not hold it", async () => {
    const user = userEvent.setup();
    const engine = engineWithAFolder();
    engine.seed(3, (index) => ({ state: "completed", file_name: `done-${String(index)}.bin` }));
    const { downloads } = await renderApp(engine);

    await user.click(screen.getByRole("button", { name: /^Completed/ }));
    await user.type(
      screen.getByRole("searchbox", { name: "Search the downloads" }),
      "done-1{Enter}",
    );
    await waitFor(() => {
      expect(rows()).toHaveLength(1);
    });

    await user.click(screen.getByRole("button", { name: "Add" }));
    fill(oneDialog().getByRole("textbox", { name: "Address" }), addressOf("new.zip"));
    await user.click(oneDialog().getByRole("button", { name: "Add download" }));

    await waitFor(() => {
      expect(rows()).toHaveLength(4);
    });
    expect(screen.getByRole("button", { name: /^All/ })).toHaveAttribute("aria-current", "page");
    expect(screen.getByRole("searchbox", { name: "Search the downloads" })).toHaveValue("");
    expect(downloads.list.window.getState().query).toMatchObject({ group: "all", text: "" });
    // The newest stands first.
    expect(within(rows()[0] as HTMLElement).getByText("new.zip")).toBeInTheDocument();
  });

  it("shows the download that already has an address when the user asks for it: found by its address, and selected", async () => {
    const user = userEvent.setup();
    const engine = engineWithAFolder();
    engine.seed(5);
    const has = engine.add({ url: addressOf("have.zip"), file_name: "have.zip", state: "paused" });
    await renderApp(engine);

    await user.click(screen.getByRole("button", { name: "Add" }));
    fill(oneDialog().getByRole("textbox", { name: "Address" }), addressOf("have.zip"));
    await user.click(oneDialog().getByRole("button", { name: "Add download" }));
    await user.click(await oneDialog().findByRole("button", { name: "Show it in the list" }));

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    await waitFor(() => {
      expect(rows()).toHaveLength(1);
    });
    expect(screen.getByRole("searchbox", { name: "Search the downloads" })).toHaveValue(has.url);
    expect(rows()[0]).toHaveAttribute("aria-selected", "true");
    expect(screen.getByText("1 selected")).toBeInTheDocument();
    // Nothing was added for it.
    expect(adds(engine)).toEqual(["downloads.add"]);
    expect(engine.row(7)).toBeUndefined();
  });

  it("adds many through their dialog, shows them, and says how many were added", async () => {
    const user = userEvent.setup();
    const { engine } = await renderApp();

    await user.click(screen.getByRole("button", { name: "Add many" }));
    fill(
      manyDialog().getByRole("textbox", { name: "Addresses" }),
      `${addressOf("a.zip")}\n${addressOf("b.zip")}\n${addressOf("c.zip")}`,
    );
    await user.click(await manyDialog().findByRole("button", { name: "Check 3 addresses" }));
    await user.click(await manyDialog().findByRole("button", { name: "Add 3 downloads" }));

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    await waitFor(() => {
      expect(rows()).toHaveLength(3);
    });
    expect(saidLast()).toBe("Added 3 downloads.");
    expect(adds(engine)).toEqual(["downloads.add_batch", "downloads.add_batch"]);
  });
});

describe("a paste into the window, and a drop on it", () => {
  it("opens the dialog for one address with the address that was pasted, and adds nothing by itself", async () => {
    const { engine } = await renderApp();

    paste(grid(), `  ${addressOf("pasted.iso")}\n`);

    expect(await oneDialog().findByRole("textbox", { name: "Address" })).toHaveValue(
      addressOf("pasted.iso"),
    );
    // The server is asked about what was pasted; the download waits for the user's word.
    await oneDialog().findByText("pasted.iso");
    expect(engine.count("downloads.probe")).toBe(1);
    expect(adds(engine)).toEqual([]);
    expect(engine.row(1)).toBeUndefined();
  });

  it("opens the dialog for many with the addresses of a paste that holds several, and says what it left out", async () => {
    const { engine } = await renderApp();
    const text = `first ${addressOf("a.zip")}, then ${addressOf("b.zip")} and ${addressOf("a.zip")} again`;

    paste(document.body, text);

    expect(await manyDialog().findByRole("textbox", { name: "Addresses" })).toHaveValue(
      `${addressOf("a.zip")}\n${addressOf("b.zip")}\n`,
    );
    expect(manyDialog().getByText("1 address more stood in it a second time.")).toBeInTheDocument();
    expect(
      await manyDialog().findByRole("button", { name: "Check 2 addresses" }),
    ).toBeInTheDocument();
    expect(engine.requests.filter((request) => request.method.startsWith("downloads.add"))).toEqual(
      [],
    );
  });

  it("opens the dialog for one address, empty, and says that a paste held no address", async () => {
    await renderApp();

    paste(grid(), "nothing of the kind");

    expect(await oneDialog().findByRole("textbox", { name: "Address" })).toHaveValue("");
    expect(
      oneDialog().getByText("What was pasted holds no http or https address."),
    ).toBeInTheDocument();
  });

  it("leaves a paste into a field to that field, and a paste while a dialog is open to that dialog", async () => {
    const user = userEvent.setup();
    const { engine } = await renderApp();

    paste(screen.getByRole("searchbox", { name: "Search the downloads" }), addressOf("a.zip"));
    await act(async () => {
      await Promise.resolve();
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Settings" }));
    paste(screen.getByRole("dialog", { name: "Settings" }), addressOf("a.zip"));
    await act(async () => {
      await Promise.resolve();
    });
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    expect(engine.count("downloads.probe")).toBe(0);
  });

  it("opens the dialogs with what a drop held: a link, a text, and the content of text files", async () => {
    const { engine } = await renderApp();

    // A link that was dragged out of a browser: the list of links goes before its text.
    const link = dragged({
      "text/uri-list": `# a remark\r\n${addressOf("linked.zip")}\r\n`,
      "text/plain": "a link",
    });
    expect(fireEvent.dragOver(grid(), { dataTransfer: link })).toBe(false);
    expect(link.dropEffect).toBe("copy");
    expect(fireEvent.drop(grid(), { dataTransfer: link })).toBe(false);
    expect((await oneDialogOpened()).getByRole("textbox", { name: "Address" })).toHaveValue(
      addressOf("linked.zip"),
    );
    fireEvent.click(oneDialog().getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });

    // Two text files: their content is read, and their names and paths are nobody's business.
    const files = [
      new File([`${addressOf("one.bin")}\n${addressOf("two.bin")}\n`], "MARKED-NAME.txt"),
      new File([`see ${addressOf("three.bin")}`], "more.lst"),
    ];
    fireEvent.drop(document.body, { dataTransfer: dragged({}, files) });
    expect((await manyDialogOpened()).getByRole("textbox", { name: "Addresses" })).toHaveValue(
      `${addressOf("one.bin")}\n${addressOf("two.bin")}\n${addressOf("three.bin")}\n`,
    );
    expect(document.documentElement.outerHTML).not.toContain("MARKED-NAME");
    expect(adds(engine)).toEqual([]);
  });

  it("says that a drop held no address, and which file of it was not read", async () => {
    await renderApp();
    const large = new File([new Uint8Array(4 * 1024 * 1024 + 1)], "film.mkv");

    fireEvent.drop(grid(), { dataTransfer: dragged({}, [large]) });

    expect(
      (await oneDialogOpened()).getByText(
        "What was dropped holds no http or https address. Not read: film.mkv. A file is read as text where it is no larger than 4 MiB, sixteen files at a time.",
      ),
    ).toBeInTheDocument();
    expect(oneDialog().getByRole("textbox", { name: "Address" })).toHaveValue("");
  });

  it("takes a dragged file from the WebView wherever it is dropped, and a dragged text only where no field takes it", async () => {
    const user = userEvent.setup();
    await renderApp();
    const search = screen.getByRole("searchbox", { name: "Search the downloads" });
    const file = dragged({}, [new File(["x"], "a.txt")]);
    const text = dragged({ "text/plain": addressOf("a.zip") });
    const other = dragged({ "application/x-something": "x" });

    // A text that is dragged onto a field is the field's, as ever.
    expect(fireEvent.dragOver(search, { dataTransfer: text })).toBe(true);
    expect(fireEvent.drop(search, { dataTransfer: text })).toBe(true);
    // A file is taken there too: left to it, the WebView would go to the file.
    expect(fireEvent.dragOver(search, { dataTransfer: file })).toBe(false);
    // What the page does not read is left alone.
    expect(fireEvent.dragOver(grid(), { dataTransfer: other })).toBe(true);
    expect(fireEvent.drop(grid(), { dataTransfer: other })).toBe(true);
    await act(async () => {
      await Promise.resolve();
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    // While a dialog is open, a drop is taken from the WebView and opens nothing.
    await user.click(screen.getByRole("button", { name: "Settings" }));
    expect(fireEvent.dragOver(document.body, { dataTransfer: file })).toBe(false);
    expect(file.dropEffect).toBe("none");
    expect(fireEvent.drop(document.body, { dataTransfer: file })).toBe(false);
    await act(async () => {
      await Promise.resolve();
    });
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });
});

describe("a user and a password, after the dialog that took them", () => {
  it("are in nothing the page holds: not in its document, not in its fields, and not in its data", async () => {
    const user = userEvent.setup();
    const { engine, store, downloads } = await renderApp();

    await user.click(screen.getByRole("button", { name: "Add" }));
    fill(oneDialog().getByRole("textbox", { name: "Address" }), addressOf("a.zip"));
    fill(oneDialog().getByRole("textbox", { name: "User" }), "MARKED-USER");
    fill(oneDialog().getByLabelText("Password"), "MARKED-PASSWORD");
    await user.click(oneDialog().getByRole("button", { name: "Add download" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    await waitFor(() => {
      expect(rows()).toHaveLength(1);
    });

    // They went to the engine, in the one request that added the download.
    expect(engine.credentialsGiven.get(1)).toEqual({
      user: "MARKED-USER",
      password: "MARKED-PASSWORD",
    });
    const carrying = engine.requests.filter((request) =>
      JSON.stringify(request.params).includes("MARKED-"),
    );
    expect(carrying.map((request) => request.method)).toEqual(["downloads.add"]);

    // The document, and what its fields hold.
    expect(document.documentElement.outerHTML).not.toContain("MARKED-");
    for (const field of document.querySelectorAll<HTMLInputElement>("input, textarea")) {
      expect(field.value).not.toContain("MARKED-");
    }
    // Everything the page holds of the engine and of the downloads.
    const held = JSON.stringify({
      app: store.getState(),
      window: downloads.list.window.getState(),
      rows: downloads.list.window.getState().order.map((id) => downloads.list.rows.get(id)),
      counts: downloads.counts.state.getState(),
      selection: [...downloads.selection.state.getState().rows.values()],
      cursor: downloads.selection.state.getState().cursor,
      commands: downloads.commands.state.getState(),
      said: downloads.announcer.said.getState(),
    });
    expect(held).toContain("a.zip");
    expect(held).not.toContain("MARKED-");

    // And a dialog that is opened afterwards begins with nothing.
    await user.click(screen.getByRole("button", { name: "Add" }));
    expect(oneDialog().getByRole("textbox", { name: "Address" })).toHaveValue("");
    expect(oneDialog().getByRole("textbox", { name: "User" })).toHaveValue("");
    expect(oneDialog().getByLabelText("Password")).toHaveValue("");
  });
});

describe("links a browser offers through its menu", () => {
  it("opens the dialog for many addresses with them, adds nothing by itself, and is followed only while it can add", async () => {
    const { engine } = await renderApp();
    await waitFor(() => {
      expect(engine.followsTheBrowser()).toBe(true);
    });

    act(() => {
      engine.offerLinks({
        browser: "edge",
        urls: [addressOf("a.zip"), addressOf("b.zip"), addressOf("a.zip")],
        page: addressOf("index.html"),
      });
    });
    const dialog = await manyDialogOpened();
    expect(dialog.getByRole("textbox", { name: "Addresses" })).toHaveValue(
      `${addressOf("a.zip")}\n${addressOf("b.zip")}\n`,
    );
    expect(
      dialog.getByText(
        "Microsoft Edge offered 2 links. Nothing is added until you add it. 1 address more stood in it a second time.",
      ),
    ).toBeInTheDocument();
    expect(adds(engine)).toEqual([]);
  });

  it("keeps links that come while a dialog adds, and opens them when it closes", async () => {
    const user = userEvent.setup();
    const { engine } = await renderApp();
    await waitFor(() => {
      expect(engine.followsTheBrowser()).toBe(true);
    });
    await user.click(screen.getByRole("button", { name: "Add" }));
    fill(oneDialog().getByRole("textbox", { name: "Address" }), addressOf("typed.zip"));

    act(() => {
      engine.offerLinks({ browser: "firefox", urls: [addressOf("c.zip")] });
      engine.offerLinks({ browser: "brave", urls: [addressOf("d.zip")] });
    });
    // What the user is typing is left as it is.
    expect(oneDialog().getByRole("textbox", { name: "Address" })).toHaveValue(
      addressOf("typed.zip"),
    );

    await user.click(oneDialog().getByRole("button", { name: "Cancel" }));
    const dialog = await manyDialogOpened();
    expect(dialog.getByRole("textbox", { name: "Addresses" })).toHaveValue(
      `${addressOf("c.zip")}\n${addressOf("d.zip")}\n`,
    );
    expect(dialog.getByText(/^Mozilla Firefox, Brave offered 2 links\./u)).toBeInTheDocument();
  });

  it("opens the Media dialog for the media of a page a browser offers, with the page to look up and the addresses listed, and takes them to the dialog for many addresses at the user's word (subphase 8G)", async () => {
    const user = userEvent.setup();
    const { engine } = await renderApp();
    await waitFor(() => {
      expect(engine.followsTheBrowser()).toBe(true);
    });
    // The one topic followed for a browser carries both offers, and nothing else is followed
    // for them (docs/roadmap.md, D129).
    expect(engine.following()).toContain("browser");

    act(() => {
      engine.offerMedia({
        browser: "edge",
        page: addressOf("watch.html"),
        urls: [addressOf("film.mp4"), addressOf("film.mp3"), addressOf("film.mp4")],
      });
    });
    const dialog = within(await screen.findByRole("dialog", { name: "Add media" }));
    expect(dialog.getByRole("textbox", { name: "Address of the page" })).toHaveValue(
      addressOf("watch.html"),
    );
    expect(dialog.getByText("Microsoft Edge offered this page.")).toBeInTheDocument();
    const listed = within(dialog.getByRole("list", { name: "Addresses of media on the page" }))
      .getAllByRole("listitem")
      .map((item) => item.textContent);
    expect(listed).toEqual([addressOf("film.mp4"), addressOf("film.mp3")]);
    expect(adds(engine)).toEqual([]);

    await user.click(dialog.getByRole("button", { name: "Add 2 as plain downloads" }));
    // Links a browser offers while the one dialog closes and the next opens wait, as they do
    // while a dialog adds: the addresses of the media open first, the links after them.
    act(() => {
      engine.offerLinks({ browser: "brave", urls: [addressOf("d.zip")] });
    });
    const many = await manyDialogOpened();
    expect(many.getByRole("textbox", { name: "Addresses" })).toHaveValue(
      `${addressOf("film.mp4")}\n${addressOf("film.mp3")}\n`,
    );
    expect(
      many.getByText(
        "Microsoft Edge found 2 addresses of media on the page. Nothing is added until you add it.",
      ),
    ).toBeInTheDocument();
    expect(adds(engine)).toEqual([]);
    await user.click(many.getByRole("button", { name: "Cancel" }));
    const links = await manyDialogOpened();
    await waitFor(() => {
      expect(links.getByRole("textbox", { name: "Addresses" })).toHaveValue(
        `${addressOf("d.zip")}\n`,
      );
    });
    expect(links.getByText(/^Brave offered 1 link\./u)).toBeInTheDocument();
    await user.click(links.getByRole("button", { name: "Cancel" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Add many downloads" })).not.toBeInTheDocument();
    });
  });

  it("keeps the newest media a browser offers while a dialog adds, after the links that waited", async () => {
    const user = userEvent.setup();
    const { engine } = await renderApp();
    await waitFor(() => {
      expect(engine.followsTheBrowser()).toBe(true);
    });
    await user.click(screen.getByRole("button", { name: "Add" }));

    act(() => {
      engine.offerMedia({ browser: "firefox", page: addressOf("first.html"), urls: [] });
      engine.offerLinks({ browser: "brave", urls: [addressOf("d.zip")] });
      engine.offerMedia({ browser: "firefox", page: addressOf("second.html"), urls: [] });
    });
    await user.click(oneDialog().getByRole("button", { name: "Cancel" }));
    const many = await manyDialogOpened();
    expect(many.getByRole("textbox", { name: "Addresses" })).toHaveValue(`${addressOf("d.zip")}\n`);
    await user.click(many.getByRole("button", { name: "Cancel" }));
    const media = within(await screen.findByRole("dialog", { name: "Add media" }));
    expect(media.getByRole("textbox", { name: "Address of the page" })).toHaveValue(
      addressOf("second.html"),
    );
    expect(media.getByText("Mozilla Firefox offered this page.")).toBeInTheDocument();
    expect(adds(engine)).toEqual([]);
  });

  it("follows no links of an engine that takes none from a browser", async () => {
    const engine = engineWithAFolder();
    engine.info = {
      ...engine.info,
      capabilities: engine.info.capabilities.filter((capability) => capability !== "browser"),
    };
    await renderApp(engine);
    await act(async () => {
      await Promise.resolve();
    });
    expect(engine.followsTheBrowser()).toBe(false);
  });
});
