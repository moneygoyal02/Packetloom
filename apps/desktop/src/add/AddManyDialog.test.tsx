import type { DownloadSummary } from "@dlm/protocol";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { EngineConnection } from "../bridge/engine";
import { MOST_FILE_BYTES } from "../bridge/handedOver";
import {
  addressOf,
  engineWithAFolder,
  engineWithAProposal,
  fill,
  FOLDER,
  noRecords,
  otherAddressOf,
  SYSTEM_FOLDER,
} from "../test/adding";
import { FakeEngine } from "../test/fakeEngine";
import {
  AddManyDialog,
  CHECKED_ROW_HEIGHT,
  NOT_ADDED_LISTED,
  type AddManyDialogProps,
} from "./AddManyDialog";

/** The dialog, open, on an engine: by default one whose user has chosen a folder. */
function renderDialog(engine = engineWithAFolder(), change: Partial<AddManyDialogProps> = {}) {
  const connection = new EngineConnection(engine, { name: "test", version: "1" });
  const onAdded = vi.fn<(rows: readonly DownloadSummary[]) => void>();
  const onClose = vi.fn<() => void>();
  const props: AddManyDialogProps = {
    opened: { text: "", note: null },
    connection,
    settings: engine.settings,
    info: engine.info,
    pickFolder: () => Promise.resolve(null),
    rememberFolder: async (folder) => {
      await connection.call("settings.set", { engine: { download_folder: folder } });
    },
    records: noRecords(connection),
    onAdded,
    onClose,
    ...change,
  };
  render(<AddManyDialog {...props} />);
  return { engine, connection, onAdded, onClose };
}

function textField(): HTMLTextAreaElement {
  return screen.getByRole("textbox", { name: "Addresses" });
}

/** The requests for a batch, as the engine received them. */
function batches(engine: FakeEngine) {
  return engine.requests
    .filter((request) => request.method === "downloads.add_batch")
    .map((request) => request.params as { urls: string[]; options?: object; check_only?: boolean });
}

/** The rows of the list of what was checked that are in the document. */
function listed(): HTMLElement[] {
  return within(screen.getByRole("list", { name: "The addresses that were checked" })).getAllByRole(
    "listitem",
  );
}

function boxOf(address: string): HTMLInputElement {
  return screen.getByRole("checkbox", { name: address });
}

/** Many addresses, each on a line. */
function lines(count: number): string {
  return Array.from({ length: count }, (_, index) => addressOf(`${String(index)}.bin`)).join("\n");
}

describe("the dialog that adds many downloads", () => {
  it("reads what is typed for its addresses, says how many it found, and asks nobody", async () => {
    const { engine } = renderDialog();

    expect(screen.getByRole("dialog", { name: "Add many downloads" })).toBeInTheDocument();
    expect(textField()).toHaveFocus();
    expect(screen.getByRole("button", { name: "Check" })).toBeInTheDocument();

    fill(
      textField(),
      `see ${addressOf("a.zip")}, then ${addressOf("b.zip")}\nand ${addressOf("a.zip")} again`,
    );

    expect(
      await screen.findByText("2 addresses read. 1 address more stood in it a second time."),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Check 2 addresses" })).toBeInTheDocument();
    expect(engine.requests).toEqual([]);
  });

  it("says that a text holds no address, and checks nothing", async () => {
    const user = userEvent.setup();
    const { engine } = renderDialog();

    await user.click(screen.getByRole("button", { name: "Check" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "No http or https address is in this text.",
    );

    fill(textField(), "nothing here");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(await screen.findByRole("status")).toHaveTextContent(
      "No http or https address is in this text.",
    );
    await user.click(screen.getByRole("button", { name: "Check" }));
    expect(engine.requests).toEqual([]);
  });

  it("checks first and adds nothing by it, and lists every address with whether it would be taken and why not", async () => {
    const user = userEvent.setup();
    const engine = engineWithAFolder();
    engine.add({ url: addressOf("have.zip") });
    engine.notTaken.set(addressOf("blocked.zip"), {
      code: "url_blocked",
      message: "the address leads into the local network",
    });
    const text = [
      addressOf("new.zip"),
      addressOf("have.zip"),
      addressOf("blocked.zip"),
      addressOf("other.zip"),
    ].join("\n");
    renderDialog(engine, { opened: { text, note: null } });

    await user.click(screen.getByRole("button", { name: "Check 4 addresses" }));

    expect(
      await screen.findByText("2 would be taken, 2 would not. No server has been asked."),
    ).toBeInTheDocument();
    expect(batches(engine)).toEqual([
      { urls: text.split("\n"), options: { folder: FOLDER }, check_only: true },
    ]);
    // Nothing was added, and no server was asked.
    expect(engine.row(2)).toBeUndefined();
    expect(engine.count("downloads.probe")).toBe(0);

    const rows = listed();
    expect(rows.map((row) => row.textContent)).toEqual([
      `${addressOf("new.zip")}Would be taken`,
      `${addressOf("have.zip")}the address is on record already, as download 1`,
      `${addressOf("blocked.zip")}the address leads into the local network`,
      `${addressOf("other.zip")}Would be taken`,
    ]);
    // What would be taken is ticked; what would not be, is not, and says why to whoever asks it.
    expect(boxOf(addressOf("new.zip"))).toBeChecked();
    expect(boxOf(addressOf("other.zip"))).toBeChecked();
    expect(boxOf(addressOf("have.zip"))).not.toBeChecked();
    expect(boxOf(addressOf("have.zip"))).toHaveAttribute("aria-disabled", "true");
    expect(boxOf(addressOf("have.zip"))).toHaveAccessibleDescription(
      "the address is on record already, as download 1",
    );
    expect(boxOf(addressOf("blocked.zip"))).not.toBeChecked();
    expect(screen.getByRole("button", { name: "Add 2 downloads" })).toBeInTheDocument();
  });

  it("adds what the user left ticked, and nothing else", async () => {
    const user = userEvent.setup();
    const engine = engineWithAFolder();
    engine.add({ url: addressOf("have.zip") });
    const text = [
      addressOf("a.zip"),
      addressOf("have.zip"),
      addressOf("b.zip"),
      addressOf("c.zip"),
    ].join("\n");
    const { onAdded, onClose } = renderDialog(engine, { opened: { text, note: null } });

    await user.click(screen.getByRole("button", { name: "Check 4 addresses" }));
    await screen.findByRole("button", { name: "Add 3 downloads" });

    // One tick is taken away; and an address that would not be taken takes none.
    await user.click(boxOf(addressOf("b.zip")));
    await user.click(boxOf(addressOf("have.zip")));
    expect(boxOf(addressOf("have.zip"))).not.toBeChecked();
    await user.click(screen.getByRole("button", { name: "Add 2 downloads" }));

    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });
    expect(batches(engine)[1]).toEqual({
      urls: [addressOf("a.zip"), addressOf("c.zip")],
      options: { folder: FOLDER },
    });
    expect(onAdded.mock.calls[0]?.[0].map((row) => row.url)).toEqual([
      addressOf("a.zip"),
      addressOf("c.zip"),
    ]);
    // Everything that was ticked was added: the dialog has nothing more to say.
    await waitFor(() => {
      expect(onClose).toHaveBeenCalledTimes(1);
    });
    expect(engine.row(4)).toBeUndefined();
  });

  it("ticks all that would be taken, or none, and adds nothing while nothing is ticked", async () => {
    const user = userEvent.setup();
    const engine = engineWithAFolder();
    const text = [addressOf("a.zip"), otherAddressOf("b.zip"), addressOf("c.zip")].join("\n");
    // The second is no address the page reads: two are checked.
    const { onAdded } = renderDialog(engine, { opened: { text, note: null } });
    await user.click(screen.getByRole("button", { name: "Check 2 addresses" }));
    await screen.findByRole("button", { name: "Add 2 downloads" });

    await user.click(screen.getByRole("button", { name: "Untick all" }));
    expect(boxOf(addressOf("a.zip"))).not.toBeChecked();
    await user.click(screen.getByRole("button", { name: "Add 0 downloads" }));
    expect(await screen.findByText("No address is ticked.")).toBeInTheDocument();
    expect(batches(engine)).toHaveLength(1);
    expect(onAdded).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Tick all that would be taken" }));
    expect(boxOf(addressOf("a.zip"))).toBeChecked();
    expect(boxOf(addressOf("c.zip"))).toBeChecked();
    expect(screen.getByRole("button", { name: "Add 2 downloads" })).toBeInTheDocument();
  });

  it("goes back to the text, which is as it was, and checks again what it then holds", async () => {
    const user = userEvent.setup();
    const engine = engineWithAFolder();
    const { onAdded } = renderDialog(engine, {
      opened: { text: `${addressOf("a.zip")}\n${addressOf("b.zip")}\n`, note: null },
    });

    await user.click(screen.getByRole("button", { name: "Check 2 addresses" }));
    await screen.findByRole("button", { name: "Add 2 downloads" });
    await user.click(screen.getByRole("button", { name: "Back" }));

    expect(textField()).toHaveValue(`${addressOf("a.zip")}\n${addressOf("b.zip")}\n`);
    expect(screen.queryByRole("list")).not.toBeInTheDocument();
    fill(textField(), `${textField().value}${addressOf("c.zip")}`);
    await user.click(await screen.findByRole("button", { name: "Check 3 addresses" }));
    await screen.findByRole("button", { name: "Add 3 downloads" });

    expect(batches(engine).map((batch) => batch.urls.length)).toEqual([2, 3]);
    expect(onAdded).not.toHaveBeenCalled();
    expect(engine.row(1)).toBeUndefined();
  });

  it("says which addresses were not added after all, with the reasons, and stays until it is closed", async () => {
    const user = userEvent.setup();
    const engine = engineWithAFolder();
    const text = [addressOf("a.zip"), addressOf("b.zip")].join("\n");
    const { onAdded, onClose } = renderDialog(engine, { opened: { text, note: null } });

    await user.click(screen.getByRole("button", { name: "Check 2 addresses" }));
    await screen.findByRole("button", { name: "Add 2 downloads" });
    // Between the check and the word to add, another client put one of them on record.
    engine.add({ url: addressOf("b.zip") });
    await user.click(screen.getByRole("button", { name: "Add 2 downloads" }));

    expect(await screen.findByText("Added 1 download. 1 address not added:")).toBeInTheDocument();
    expect(screen.getByText(addressOf("b.zip"))).toBeInTheDocument();
    expect(screen.getByText("the address is on record already, as download 1")).toBeInTheDocument();
    expect(onAdded).toHaveBeenCalledTimes(1);
    expect(onAdded.mock.calls[0]?.[0].map((row) => row.url)).toEqual([addressOf("a.zip")]);
    expect(onClose).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("says how far it came when the engine cannot be asked on, and what it has not asked for", async () => {
    const user = userEvent.setup();
    const engine = engineWithAFolder();
    const { onAdded } = renderDialog(engine, { opened: { text: lines(2300), note: null } });

    await user.click(screen.getByRole("button", { name: "Check 2,300 addresses" }));
    await screen.findByRole("button", { name: "Add 2,300 downloads" });
    // The first request is answered late, as one that takes its time; the second fails.
    const held = engine.hold("downloads.add_batch");
    await user.click(screen.getByRole("button", { name: "Add 2,300 downloads" }));
    expect(await screen.findByText("Adding: 0 of 2,300.")).toBeInTheDocument();
    // Nothing more can be asked for meanwhile, and the ticks stay as they are.
    expect(screen.getByRole("button", { name: "Add 2,300 downloads" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    expect(screen.getByRole("button", { name: "Back" })).toHaveAttribute("aria-disabled", "true");
    expect(screen.queryByRole("button", { name: "Untick all" })).not.toBeInTheDocument();
    await user.click(boxOf(addressOf("0.bin")));
    expect(boxOf(addressOf("0.bin"))).toBeChecked();
    engine.failNext("downloads.add_batch", "internal", "internal error (reference 9)");
    held.end();

    expect(
      await screen.findByText(
        "The engine could not be asked on. internal error (reference 9) 1,300 addresses not asked for.",
      ),
    ).toBeInTheDocument();
    expect(screen.getByText("Added 1,000 downloads.")).toBeInTheDocument();
    expect(onAdded.mock.calls[0]?.[0]).toHaveLength(1000);
  });

  it("lists no more than fifty of the addresses that were not added, and counts the others", async () => {
    const user = userEvent.setup();
    const engine = engineWithAFolder();
    renderDialog(engine, { opened: { text: lines(60), note: null } });

    await user.click(screen.getByRole("button", { name: "Check 60 addresses" }));
    await screen.findByRole("button", { name: "Add 60 downloads" });
    engine.foldersNotThere.add(FOLDER);
    await user.click(screen.getByRole("button", { name: "Add 60 downloads" }));

    expect(
      await screen.findByText("Added 0 downloads. 60 addresses not added:"),
    ).toBeInTheDocument();
    expect(screen.getAllByText("the destination folder does not exist")).toHaveLength(
      NOT_ADDED_LISTED,
    );
    expect(screen.getByText("and 10 addresses more")).toBeInTheDocument();
  });

  it("checks and adds a thousand addresses in a request", async () => {
    const user = userEvent.setup();
    const engine = engineWithAFolder();
    const { onAdded } = renderDialog(engine, { opened: { text: lines(2001), note: null } });

    await user.click(screen.getByRole("button", { name: "Check 2,001 addresses" }));
    expect(
      await screen.findByText("2,001 addresses would be taken. No server has been asked."),
    ).toBeInTheDocument();
    const held = engine.hold("downloads.add_batch");
    await user.click(screen.getByRole("button", { name: "Add 2,001 downloads" }));
    expect(await screen.findByText("Adding: 0 of 2,001.")).toBeInTheDocument();
    held.release(1);
    // It says how far it is after each request.
    expect(await screen.findByText("Adding: 1,000 of 2,001.")).toBeInTheDocument();
    held.end();
    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });

    // No request names more than a thousand, and none is left with one address by itself.
    expect(batches(engine).map((batch) => [batch.urls.length, batch.check_only ?? false])).toEqual([
      [1000, true],
      [999, true],
      [2, true],
      [1000, false],
      [999, false],
      [2, false],
    ]);
    expect(onAdded.mock.calls[0]?.[0]).toHaveLength(2001);
  });

  it("keeps the rows in sight in the document and a few beside them, however many addresses were checked", async () => {
    const user = userEvent.setup();
    renderDialog(engineWithAFolder(), { opened: { text: lines(2300), note: null } });
    await user.click(screen.getByRole("button", { name: "Check 2,300 addresses" }));
    await screen.findByRole("button", { name: "Add 2,300 downloads" });

    const list = screen.getByRole("list", { name: "The addresses that were checked" });
    expect(listed()).toHaveLength(10);
    expect(listed()[0]).toHaveAttribute("aria-setsize", "2300");
    expect(listed()[0]).toHaveAttribute("aria-posinset", "1");
    expect(list.style.height).toBe(`${String(2300 * CHECKED_ROW_HEIGHT)}px`);

    const scrolled = list.parentElement;
    if (scrolled === null) {
      throw new Error("the list stands in what is scrolled");
    }
    scrolled.scrollTop = 1000 * CHECKED_ROW_HEIGHT;
    fireEvent.scroll(scrolled);

    const rows = listed();
    expect(rows).toHaveLength(14);
    expect(rows[0]).toHaveAttribute("aria-posinset", "997");
    expect(rows.at(-1)).toHaveAttribute("aria-posinset", "1010");
    expect(boxOf(addressOf("1000.bin"))).toBeChecked();
    // A tick that is taken away where nobody looks any more stays away.
    await user.click(boxOf(addressOf("1000.bin")));
    scrolled.scrollTop = 0;
    fireEvent.scroll(scrolled);
    expect(screen.getByRole("button", { name: "Add 2,299 downloads" })).toBeInTheDocument();
  });

  it("reads a text file that was picked for its addresses, and holds nothing else of it", async () => {
    const { engine } = renderDialog();
    const content = `# a list, MARKED-CONTENT\n${addressOf("a.zip")}\nnot one\n${addressOf("b.zip")}\n`;
    const picked = new File([content], "MARKED-NAME.txt", { type: "text/plain" });
    const chooser = document.querySelector<HTMLInputElement>("input[type=file]");
    if (chooser === null) {
      throw new Error("the dialog has a file chooser");
    }
    // The page is handed what the user picks, and asks the WebView for nothing else.
    expect(chooser).not.toHaveAttribute("webkitdirectory");

    fill(textField(), addressOf("typed.zip"));
    fireEvent.change(chooser, { target: { files: [picked] } });

    await waitFor(() => {
      expect(textField()).toHaveValue(
        `${addressOf("typed.zip")}\n${addressOf("a.zip")}\n${addressOf("b.zip")}\n`,
      );
    });
    expect(await screen.findByText("3 addresses read.")).toBeInTheDocument();
    expect(document.documentElement.outerHTML).not.toContain("MARKED-");
    expect(textField().value).not.toContain("MARKED-");
    expect(engine.requests).toEqual([]);
  });

  it("names a file it did not read, and one that holds no address", async () => {
    renderDialog();
    const chooser = document.querySelector<HTMLInputElement>("input[type=file]");
    if (chooser === null) {
      throw new Error("the dialog has a file chooser");
    }

    const large = new File([new Uint8Array(MOST_FILE_BYTES + 1)], "large.iso");
    fireEvent.change(chooser, { target: { files: [large] } });
    expect(await screen.findByText(/^Not read: large\.iso\./)).toBeInTheDocument();
    expect(textField()).toHaveValue("");

    fireEvent.change(chooser, { target: { files: [new File(["no address"], "notes.txt")] } });
    expect(
      await screen.findByText("No http or https address is in notes.txt."),
    ).toBeInTheDocument();
    expect(textField()).toHaveValue("");
  });

  it("has no field for a name or a digest, which are for one file, and sends what it has fields for", async () => {
    const user = userEvent.setup();
    const engine = engineWithAFolder();
    const text = [addressOf("a.zip"), addressOf("b.zip")].join("\n");
    const { onAdded } = renderDialog(engine, { opened: { text, note: null } });

    expect(screen.queryByRole("textbox", { name: "Name of the file" })).not.toBeInTheDocument();
    expect(
      screen.queryByRole("textbox", { name: "Digest the file must have" }),
    ).not.toBeInTheDocument();
    await user.selectOptions(screen.getByRole("combobox", { name: "Priority" }), "Low");
    fill(screen.getByRole("textbox", { name: "The text of a checksum file" }), "00ff  a.zip");
    fill(screen.getByRole("textbox", { name: "User" }), "MARKED-USER");
    fill(screen.getByLabelText("Password"), "MARKED-PASSWORD");
    await user.click(screen.getByRole("checkbox", { name: "Put them on record paused" }));

    await user.click(screen.getByRole("button", { name: "Check 2 addresses" }));
    await user.click(await screen.findByRole("button", { name: "Add 2 downloads" }));
    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });

    const shared = {
      folder: FOLDER,
      checksum_text: "00ff  a.zip",
      priority: "low",
      start_paused: true,
    };
    expect(batches(engine)).toEqual([
      // The check carries no user and no password; what adds, does.
      { urls: text.split("\n"), options: shared, check_only: true },
      {
        urls: text.split("\n"),
        options: { ...shared, credentials: { user: "MARKED-USER", password: "MARKED-PASSWORD" } },
      },
    ]);
    const carrying = engine.requests.filter((request) =>
      JSON.stringify(request.params).includes("MARKED-"),
    );
    expect(carrying).toHaveLength(1);
    expect(onAdded.mock.calls[0]?.[0].map((row) => row.state)).toEqual(["paused", "paused"]);
  });

  it("makes a folder the one of the settings when its box is ticked and downloads are added, not when they are checked", async () => {
    const user = userEvent.setup();
    const engine = engineWithAProposal();
    const text = [addressOf("a.zip"), addressOf("b.zip")].join("\n");
    const { onAdded } = renderDialog(engine, { opened: { text, note: null } });

    expect(screen.getByRole("textbox", { name: "Folder" })).toHaveValue(SYSTEM_FOLDER);
    await user.click(
      screen.getByRole("checkbox", { name: "Use this folder for the downloads that follow" }),
    );
    await user.click(screen.getByRole("button", { name: "Check 2 addresses" }));
    await screen.findByRole("button", { name: "Add 2 downloads" });
    expect(engine.count("settings.set")).toBe(0);
    expect(engine.settings.engine?.download_folder).toBeUndefined();

    await user.click(screen.getByRole("button", { name: "Add 2 downloads" }));
    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });
    expect(engine.settings.engine?.download_folder).toBe(SYSTEM_FOLDER);
    expect(batches(engine)[1]?.options).toEqual({ folder: SYSTEM_FOLDER });
  });

  it("says why a check was refused as a whole, and what is missing before one is asked for", async () => {
    const user = userEvent.setup();
    const engine = new FakeEngine();
    const text = [addressOf("a.zip"), addressOf("b.zip")].join("\n");
    renderDialog(engine, { opened: { text, note: null } });

    await user.click(screen.getByRole("button", { name: "Check 2 addresses" }));
    expect(
      await screen.findByText("Give the folder the file goes into first."),
    ).toBeInTheDocument();
    expect(batches(engine)).toEqual([]);

    fill(screen.getByRole("textbox", { name: "Folder" }), "Downloads");
    await user.click(screen.getByRole("button", { name: "Check 2 addresses" }));
    expect(
      await screen.findByText(
        "The addresses could not be checked. options.folder must be an absolute path",
      ),
    ).toBeInTheDocument();
    // The text is still there to be checked again.
    expect(textField()).toHaveValue(text);
    expect(screen.getByRole("button", { name: "Check 2 addresses" })).toBeInTheDocument();
  });

  it("says what there was to say of what a paste or a drop held", () => {
    renderDialog(engineWithAFolder(), {
      opened: {
        text: `${addressOf("a.zip")}\n${addressOf("b.zip")}\n`,
        note: "Not read: large.iso. A file is read as text where it is no larger than 4 MiB, sixteen files at a time.",
      },
    });
    expect(screen.getByText(/^Not read: large\.iso\./)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Check 2 addresses" })).toBeInTheDocument();
  });
});
