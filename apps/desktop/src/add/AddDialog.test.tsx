import type { DownloadSummary } from "@dlm/protocol";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { EngineConnection } from "../bridge/engine";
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
import { AddDialog, type AddDialogProps } from "./AddDialog";

interface Rendered {
  engine: FakeEngine;
  connection: EngineConnection;
  props: AddDialogProps;
  onAdded: ReturnType<typeof vi.fn<(row: DownloadSummary) => void>>;
  onShow: ReturnType<typeof vi.fn<(row: DownloadSummary) => void>>;
  onClose: ReturnType<typeof vi.fn<() => void>>;
  pickFolder: ReturnType<typeof vi.fn<(title: string, startIn?: string) => Promise<string | null>>>;
  again(change: Partial<AddDialogProps>): void;
}

/** The dialog, open, on an engine: by default one whose user has chosen a folder. */
function renderDialog(
  engine = engineWithAFolder(),
  change: Partial<AddDialogProps> = {},
): Rendered {
  const connection = new EngineConnection(engine, { name: "test", version: "1" });
  const onAdded = vi.fn<(row: DownloadSummary) => void>();
  const onShow = vi.fn<(row: DownloadSummary) => void>();
  const onClose = vi.fn<() => void>();
  const pickFolder = vi.fn<(title: string, startIn?: string) => Promise<string | null>>(() =>
    Promise.resolve(null),
  );
  const props: AddDialogProps = {
    opened: { address: "", note: null },
    connection,
    settings: engine.settings,
    info: engine.info,
    pickFolder,
    rememberFolder: async (folder) => {
      await connection.call("settings.set", { engine: { download_folder: folder } });
    },
    records: noRecords(connection),
    onAdded,
    onShow,
    onClose,
    ...change,
  };
  const view = render(<AddDialog {...props} />);
  return {
    engine,
    connection,
    props,
    onAdded,
    onShow,
    onClose,
    pickFolder,
    again: (next) => {
      view.rerender(<AddDialog {...props} {...next} />);
    },
  };
}

function addressField(): HTMLInputElement {
  return screen.getByRole("textbox", { name: "Address" });
}

function folderField(): HTMLInputElement {
  return screen.getByRole("textbox", { name: "Folder" });
}

/** What the dialog shows of what the server says. */
function server() {
  return within(screen.getByRole("region", { name: "What the server says" }));
}

/** The value the dialog shows beside a label of what the server says. */
function said(label: string): string | null {
  return server().queryByText(label, { selector: "dt" })?.nextElementSibling?.textContent ?? null;
}

/** The requests that put a download on record, as the engine received them. */
function adds(engine: FakeEngine): unknown[] {
  return engine.requests
    .filter((request) => request.method === "downloads.add")
    .map((request) => request.params);
}

describe("the dialog that adds one download", () => {
  it("opens with the keys in the address, the folder of the settings in sight, and nothing asked of anybody", () => {
    const { engine } = renderDialog();

    expect(screen.getByRole("dialog", { name: "Add a download" })).toBeInTheDocument();
    expect(addressField()).toHaveFocus();
    expect(addressField()).toHaveValue("");
    expect(folderField()).toHaveValue(FOLDER);
    expect(
      server().getByText(/The server is asked about the file when an address is pasted/),
    ).toBeInTheDocument();
    expect(engine.requests).toEqual([]);
  });

  it("asks what the server says when the address field is left, and not while the address is typed", async () => {
    const user = userEvent.setup();
    const { engine } = renderDialog();
    engine.serverSays(addressOf("a.zip"), {
      total_size: 5 * 1024 * 1024,
      content_type: "application/zip",
      claims_ranges: true,
      range_support: "yes",
    });

    await user.type(addressField(), addressOf("a.zip"));
    expect(engine.count("downloads.probe")).toBe(0);
    expect(server().getByText(/The server is asked about the file when/)).toBeInTheDocument();

    await user.tab();
    expect(await server().findByText("a.zip")).toBeInTheDocument();
    expect(engine.count("downloads.probe")).toBe(1);
    expect(said("Name")).toBe("a.zip");
    expect(said("Size")).toBe("5.0 MiB");
    expect(said("Type")).toBe("application/zip");
    expect(said("In parts")).toBe("Yes: asked for a part of the file, the server sent that part");
    // No redirect led anywhere, and none is spoken of.
    expect(said("Redirects")).toBeNull();

    // Left again with the same address in it, the field asks nothing again.
    await user.click(addressField());
    await user.tab();
    expect(engine.count("downloads.probe")).toBe(1);
    // And nothing was added by any of it.
    expect(adds(engine)).toEqual([]);
  });

  it("asks nothing when the window loses the keys while the address is typed, and asks when the field is left for another part of the dialog", async () => {
    const user = userEvent.setup();
    const { engine } = renderDialog();
    await user.type(addressField(), addressOf("half"));

    // The user goes to another window, for the rest of the address: the document has the keys
    // no longer, and the field is left for nothing in it.
    const hasTheKeys = vi.spyOn(document, "hasFocus").mockReturnValue(false);
    fireEvent.blur(addressField());
    await Promise.resolve();
    expect(engine.count("downloads.probe")).toBe(0);
    expect(server().getByText(/The server is asked about the file when/)).toBeInTheDocument();

    // Back in the window, a click on a part of the dialog that takes no keys leaves the field.
    hasTheKeys.mockReturnValue(true);
    fireEvent.blur(addressField());
    expect(await server().findByText("half")).toBeInTheDocument();
    expect(engine.count("downloads.probe")).toBe(1);
    hasTheKeys.mockRestore();
  });

  it("asks at once about an address that is pasted into the field", async () => {
    const user = userEvent.setup();
    const { engine } = renderDialog();

    await user.click(addressField());
    await user.paste(addressOf("pasted.iso"));

    expect(await server().findByText("pasted.iso")).toBeInTheDocument();
    expect(addressField()).toHaveFocus();
    expect(engine.count("downloads.probe")).toBe(1);
    expect(adds(engine)).toEqual([]);
  });

  it("asks at once about the address it was opened with, which a paste or a drop held", async () => {
    const { engine } = renderDialog(engineWithAFolder(), {
      opened: { address: addressOf("dropped.bin"), note: null },
    });

    expect(addressField()).toHaveValue(addressOf("dropped.bin"));
    expect(await server().findByText("dropped.bin")).toBeInTheDocument();
    expect(engine.count("downloads.probe")).toBe(1);
    // Asked about, and not added: that takes the user's word.
    expect(adds(engine)).toEqual([]);
  });

  it("shows what the server does not say as not known, and a claim as a claim", async () => {
    const user = userEvent.setup();
    const { engine } = renderDialog();
    engine.serverSays(addressOf("plain"), { claims_ranges: false, range_support: "unknown" });
    engine.serverSays(addressOf("claims"), { claims_ranges: true, range_support: "unknown" });
    engine.serverSays(addressOf("whole"), { claims_ranges: true, range_support: "no" });

    await user.click(addressField());
    await user.paste(addressOf("plain"));
    await server().findByText("plain");
    expect(said("Size")).toBe("Not known");
    expect(said("Type")).toBe("Not known");
    expect(said("In parts")).toBe("Not known");

    await user.clear(addressField());
    await user.paste(addressOf("claims"));
    await server().findByText("claims");
    expect(said("In parts")).toBe("The server says so, and has not been asked for a part");

    await user.clear(addressField());
    await user.paste(addressOf("whole"));
    await server().findByText("whole");
    expect(said("In parts")).toBe("No. After a pause the file begins again from its first byte");
  });

  it("says where redirects ended, and warns of a name that hides a program", async () => {
    const user = userEvent.setup();
    const { engine } = renderDialog();
    engine.serverSays(addressOf("get?id=7"), {
      file_name: "invoice.pdf.exe",
      hides_an_executable: true,
      redirects: 2,
      final_url: addressOf("mirror/invoice.pdf.exe"),
    });

    await user.click(addressField());
    await user.paste(addressOf("get?id=7"));

    expect(await server().findByText("invoice.pdf.exe")).toBeInTheDocument();
    expect(said("Redirects")).toBe(`2, to ${addressOf("mirror/invoice.pdf.exe")}`);
    expect(
      server().getByText(/looks like the name of a document and is the name of a program/),
    ).toBeInTheDocument();
  });

  it("shows a name, a type and a refusal that are written as markup as their characters", async () => {
    const user = userEvent.setup();
    const { engine } = renderDialog();
    const markup = '<img src="x" onerror="alert(1)">';
    engine.serverSays(addressOf("a"), { file_name: markup, content_type: "<b>text</b>" });
    engine.serverRefuses(addressOf("b"), "http_error", `<script>${markup}</script>`);

    await user.click(addressField());
    await user.paste(addressOf("a"));
    expect(await server().findByText(markup)).toBeInTheDocument();
    expect(said("Type")).toBe("<b>text</b>");

    await user.clear(addressField());
    await user.paste(addressOf("b"));
    expect(await server().findByText(new RegExp("<script>"))).toBeInTheDocument();
    expect(document.querySelector("img, script, b")).toBeNull();
  });

  it("says why the server could not be asked, and still lets the download be added", async () => {
    const user = userEvent.setup();
    const { engine, onAdded } = renderDialog();
    engine.serverRefuses(
      addressOf("later.zip"),
      "net_timeout",
      "the server did not answer in time",
    );

    await user.click(addressField());
    await user.paste(addressOf("later.zip"));
    expect(
      await server().findByText(
        "The server was asked and gave no answer to go by. the server did not answer in time",
      ),
    ).toBeInTheDocument();

    // Left again, the field asks once more: the server may answer by now.
    await user.tab();
    await waitFor(() => {
      expect(engine.count("downloads.probe")).toBe(2);
    });

    await user.click(screen.getByRole("button", { name: "Add download" }));
    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });
  });

  it("drops what a server says of an address that is no longer in the field", async () => {
    const user = userEvent.setup();
    const { engine } = renderDialog();
    const held = engine.hold("downloads.probe");

    fill(addressField(), addressOf("first.zip"));
    await user.tab();
    expect(await server().findByText("Asking the server.")).toBeInTheDocument();
    await waitFor(() => {
      expect(held.waiting()).toBe(1);
    });

    // The address is changed while its server is being asked.
    await user.type(addressField(), "x");
    expect(server().getByText(/The server is asked about the file when/)).toBeInTheDocument();
    held.end();
    await waitFor(() => {
      expect(held.waiting()).toBe(0);
    });
    expect(server().queryByText("first.zip")).not.toBeInTheDocument();
    expect(server().getByText(/The server is asked about the file when/)).toBeInTheDocument();
  });

  it("adds the address with the folder that was in sight, and with nothing nobody asked for", async () => {
    const user = userEvent.setup();
    const { engine, onAdded } = renderDialog();

    fill(addressField(), `  ${addressOf("a.zip")}  `);
    await user.click(screen.getByRole("button", { name: "Add download" }));

    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });
    expect(adds(engine)).toEqual([{ url: addressOf("a.zip"), options: { folder: FOLDER } }]);
    expect(onAdded.mock.calls[0]?.[0]).toMatchObject({
      id: 1,
      url: addressOf("a.zip"),
      state: "queued",
    });
    // The field was left for the answer of the dialog: no server was asked for nobody to see.
    expect(engine.count("downloads.probe")).toBe(0);
    // The folder was the one of the settings, and nothing was to be remembered.
    expect(engine.count("settings.set")).toBe(0);
  });

  it("adds with the Enter key from the address", async () => {
    const user = userEvent.setup();
    const { engine, onAdded } = renderDialog();

    fill(addressField(), addressOf("a.zip"));
    await user.type(addressField(), "{Enter}");

    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });
    expect(adds(engine)).toHaveLength(1);
  });

  it("sends every option that was filled in, in the one request", async () => {
    const user = userEvent.setup();
    const { engine, onAdded } = renderDialog();

    fill(addressField(), addressOf("get?id=7"));
    fill(screen.getByRole("textbox", { name: "Name of the file" }), "report.pdf");
    await user.selectOptions(
      screen.getByRole("combobox", { name: "If a file of that name is there" }),
      "Give the new file another name",
    );
    await user.selectOptions(screen.getByRole("combobox", { name: "Priority" }), "High");
    fill(screen.getByRole("textbox", { name: "Connections at most" }), "4");
    fill(screen.getByRole("textbox", { name: "Stop if the file grows beyond (MiB)" }), "700");
    fill(
      screen.getByRole("textbox", { name: "The page the address was found on" }),
      addressOf("page.html"),
    );
    fill(screen.getByRole("textbox", { name: "Digest the file must have" }), "sha-256:00ff");
    fill(screen.getByRole("textbox", { name: "User" }), "ada");
    fill(screen.getByLabelText("Password"), "a secret");
    await user.click(screen.getByRole("checkbox", { name: "Put it on record paused" }));
    await user.click(screen.getByRole("button", { name: "Add download" }));

    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });
    expect(adds(engine)).toEqual([
      {
        url: addressOf("get?id=7"),
        options: {
          folder: FOLDER,
          file_name: "report.pdf",
          conflict_policy: "rename",
          priority: "high",
          max_connections: 4,
          size_cap: 700 * 1024 * 1024,
          referrer: addressOf("page.html"),
          digest: "sha-256:00ff",
          credentials: { user: "ada", password: "a secret" },
          start_paused: true,
        },
      },
    ]);
    expect(onAdded.mock.calls[0]?.[0]).toMatchObject({ state: "paused", file_name: "report.pdf" });
  });

  it("says what is missing or wrong before the engine is asked, and adds nothing", async () => {
    const user = userEvent.setup();
    const { engine, onAdded } = renderDialog(new FakeEngine());

    // No address, and no folder: the settings name none, and neither does the system.
    expect(folderField()).toHaveValue("");
    expect(
      screen.getByText("No folder has been chosen for downloads yet. Type one, or choose one."),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Add download" }));
    expect(screen.getByText("Give the address of a file first.")).toBeInTheDocument();
    expect(screen.getByText("Give the folder the file goes into first.")).toBeInTheDocument();
    expect(addressField()).toHaveFocus();
    expect(addressField()).toBeInvalid();

    fill(addressField(), addressOf("a.zip"));
    expect(screen.queryByText("Give the address of a file first.")).not.toBeInTheDocument();
    fill(folderField(), FOLDER);
    expect(screen.queryByText("Give the folder the file goes into first.")).not.toBeInTheDocument();

    fill(screen.getByRole("textbox", { name: "Connections at most" }), "40");
    await user.click(screen.getByRole("button", { name: "Add download" }));
    expect(
      screen.getByText("The most connections is a whole number from 1 to 16, or nothing."),
    ).toBeInTheDocument();
    expect(adds(engine)).toEqual([]);
    expect(onAdded).not.toHaveBeenCalled();
  });

  it("shows the engine's reason where it refuses, and stays open with what was typed", async () => {
    const user = userEvent.setup();
    const { engine, onAdded, onClose } = renderDialog();

    fill(addressField(), otherAddressOf("old.zip"));
    await user.click(screen.getByRole("button", { name: "Add download" }));

    expect(
      await screen.findByText(
        "The download was not added. only http and https addresses are accepted",
      ),
    ).toBeInTheDocument();
    expect(addressField()).toHaveValue(otherAddressOf("old.zip"));
    expect(onAdded).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
    expect(engine.row(1)).toBeUndefined();

    // The next attempt begins without the words of the last.
    fill(addressField(), addressOf("new.zip"));
    await user.click(screen.getByRole("button", { name: "Add download" }));
    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });
    expect(screen.queryByText(/The download was not added/)).not.toBeInTheDocument();
  });

  it("closes without adding when it is cancelled", async () => {
    const user = userEvent.setup();
    const { engine, onClose, onAdded } = renderDialog();

    fill(addressField(), addressOf("a.zip"));
    await user.click(screen.getByRole("button", { name: "Cancel" }));

    expect(onClose).toHaveBeenCalledTimes(1);
    expect(onAdded).not.toHaveBeenCalled();
    expect(adds(engine)).toEqual([]);
  });

  it("says what a paste or a drop held that was no address", () => {
    renderDialog(engineWithAFolder(), {
      opened: { address: "", note: "What was pasted holds no http or https address." },
    });
    expect(screen.getByText("What was pasted holds no http or https address.")).toBeInTheDocument();
    expect(addressField()).toHaveValue("");
  });
});

describe("the folder of the dialog that adds", () => {
  it("proposes the folder the system names where the settings name none, and says that it is a proposal", async () => {
    const user = userEvent.setup();
    const { engine, onAdded } = renderDialog(engineWithAProposal());

    expect(folderField()).toHaveValue(SYSTEM_FOLDER);
    expect(folderField()).toHaveAccessibleDescription(/This folder is a proposal/);
    // The offer to make it the folder for downloads is there, and nobody has taken it.
    const box = screen.getByRole("checkbox", {
      name: "Use this folder for the downloads that follow",
    });
    expect(box).not.toBeChecked();

    fill(addressField(), addressOf("a.zip"));
    await user.click(screen.getByRole("button", { name: "Add download" }));
    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });
    // The request names the folder the dialog showed; the settings are as they were.
    expect(adds(engine)).toEqual([{ url: addressOf("a.zip"), options: { folder: SYSTEM_FOLDER } }]);
    expect(engine.count("settings.set")).toBe(0);
    expect(engine.settings.engine?.download_folder).toBeUndefined();
  });

  it("makes the folder the one of the settings when its box is ticked, before the download is added", async () => {
    const user = userEvent.setup();
    const { engine, onAdded } = renderDialog(engineWithAProposal());

    fill(addressField(), addressOf("a.zip"));
    await user.click(
      screen.getByRole("checkbox", { name: "Use this folder for the downloads that follow" }),
    );
    await user.click(screen.getByRole("button", { name: "Add download" }));

    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });
    const order = engine.requests
      .map((request) => request.method)
      .filter((method) => method === "settings.set" || method === "downloads.add");
    expect(order).toEqual(["settings.set", "downloads.add"]);
    expect(engine.settings.engine?.download_folder).toBe(SYSTEM_FOLDER);
  });

  it("adds nothing where the folder cannot be made the one of the settings, and says why", async () => {
    const user = userEvent.setup();
    const { engine, onAdded } = renderDialog(engineWithAProposal());
    engine.foldersNotThere.add("E:\\Gone");

    fill(addressField(), addressOf("a.zip"));
    fill(folderField(), "E:\\Gone");
    await user.click(
      screen.getByRole("checkbox", { name: "Use this folder for the downloads that follow" }),
    );
    await user.click(screen.getByRole("button", { name: "Add download" }));

    expect(
      await screen.findByText(
        "The folder could not be made the folder for downloads, and nothing was added. engine.download_folder: the destination folder does not exist",
      ),
    ).toBeInTheDocument();
    expect(adds(engine)).toEqual([]);
    expect(onAdded).not.toHaveBeenCalled();
  });

  it("offers no box for the folder that is the one of the settings, and one for another folder", async () => {
    const user = userEvent.setup();
    renderDialog();
    const name = "Use this folder for the downloads that follow";

    expect(screen.queryByRole("checkbox", { name })).not.toBeInTheDocument();
    fill(folderField(), `${FOLDER}\\Films`);
    expect(screen.getByRole("checkbox", { name })).not.toBeChecked();
    // Around the folder of the settings, spaces make no other folder of it.
    fill(folderField(), ` ${FOLDER} `);
    expect(screen.queryByRole("checkbox", { name })).not.toBeInTheDocument();
    await user.clear(folderField());
    expect(screen.queryByRole("checkbox", { name })).not.toBeInTheDocument();
  });

  it("takes the folder that was chosen in the system's dialog, and keeps its own when none was chosen", async () => {
    const user = userEvent.setup();
    const { pickFolder, engine, onAdded } = renderDialog();

    pickFolder.mockResolvedValueOnce(null);
    await user.click(screen.getByRole("button", { name: "Choose" }));
    expect(pickFolder).toHaveBeenCalledWith("Choose the folder for downloads", FOLDER);
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Choose" })).not.toHaveAttribute("aria-disabled");
    });
    expect(folderField()).toHaveValue(FOLDER);

    pickFolder.mockResolvedValueOnce("E:\\Films");
    await user.click(screen.getByRole("button", { name: "Choose" }));
    await waitFor(() => {
      expect(folderField()).toHaveValue("E:\\Films");
    });

    fill(addressField(), addressOf("a.zip"));
    await user.click(screen.getByRole("button", { name: "Add download" }));
    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });
    expect(adds(engine)).toEqual([{ url: addressOf("a.zip"), options: { folder: "E:\\Films" } }]);
  });

  it("shows one dialog of the system at a time, and says why a folder could not be chosen", async () => {
    const user = userEvent.setup();
    const { pickFolder } = renderDialog(new FakeEngine());
    let answer: (folder: string | null) => void = () => undefined;
    pickFolder.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    );

    await user.click(screen.getByRole("button", { name: "Choose" }));
    // With no folder in the field, the dialog is told none to open in.
    expect(pickFolder).toHaveBeenCalledWith("Choose the folder for downloads", undefined);
    await user.click(screen.getByRole("button", { name: "Choose" }));
    expect(pickFolder).toHaveBeenCalledTimes(1);
    answer(null);
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Choose" })).not.toHaveAttribute("aria-disabled");
    });

    pickFolder.mockRejectedValueOnce("a folder is being chosen already");
    await user.click(screen.getByRole("button", { name: "Choose" }));
    expect(
      await screen.findByText("A folder could not be chosen. a folder is being chosen already"),
    ).toBeInTheDocument();
  });

  it("holds the folder it opened with, whatever becomes of the settings while it is open", () => {
    const engine = engineWithAFolder();
    const { again } = renderDialog(engine);
    const settings = engine.settings.engine;
    if (settings === undefined) {
      throw new Error("the engine of this test has settings");
    }

    again({
      settings: { ...engine.settings, engine: { ...settings, download_folder: "E:\\Other" } },
    });

    // What the user saw is what the download goes into.
    expect(folderField()).toHaveValue(FOLDER);
  });
});

describe("an address that is on record already", () => {
  async function addTheSame(user: ReturnType<typeof userEvent.setup>) {
    const rendered = renderDialog();
    const has = rendered.engine.add({
      url: addressOf("a.zip"),
      file_name: "a.zip",
      state: "completed",
      added_at: new Date(2026, 10, 30, 9, 5).getTime(),
    });
    fill(addressField(), addressOf("a.zip"));
    await user.click(screen.getByRole("button", { name: "Add download" }));
    await screen.findByText("This address is on record already");
    return { ...rendered, has };
  }

  it("is not added, and the dialog says which download has it and offers three answers", async () => {
    const user = userEvent.setup();
    const { engine, onAdded } = await addTheSame(user);

    expect(
      await screen.findByText("It is a.zip: Completed, added 2026-11-30 09:05. Nothing was added."),
    ).toBeInTheDocument();
    expect(engine.row(2)).toBeUndefined();
    expect(onAdded).not.toHaveBeenCalled();
    // The keys are on the answer that changes nothing. The fields have made room for the
    // question, which names the address it is about, and take no keys meanwhile.
    expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
    expect(screen.queryByRole("textbox", { name: "Address" })).not.toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent(addressOf("a.zip"));
    const fields = screen.getByRole("dialog").querySelector("fieldset");
    expect(fields).toBeDisabled();
    expect(fields).not.toBeVisible();
    expect(screen.getByRole("button", { name: "Add it again" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show it in the list" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Add download" })).not.toBeInTheDocument();
    // The request did not ask for it to be added again.
    expect(adds(engine)).toEqual([{ url: addressOf("a.zip"), options: { folder: FOLDER } }]);
  });

  it("is added once more when the user says so, with that word in the request", async () => {
    const user = userEvent.setup();
    const { engine, onAdded } = await addTheSame(user);

    await user.click(screen.getByRole("button", { name: "Add it again" }));

    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });
    expect(adds(engine)).toEqual([
      { url: addressOf("a.zip"), options: { folder: FOLDER } },
      { url: addressOf("a.zip"), options: { folder: FOLDER, again: true } },
    ]);
    expect(onAdded.mock.calls[0]?.[0]).toMatchObject({ id: 2, url: addressOf("a.zip") });
  });

  it("is shown in the list when the user asks for that, and nothing is added", async () => {
    const user = userEvent.setup();
    const { engine, onShow, onAdded, has } = await addTheSame(user);

    await user.click(await screen.findByRole("button", { name: "Show it in the list" }));

    expect(onShow).toHaveBeenCalledTimes(1);
    expect(onShow.mock.calls[0]?.[0]).toEqual(has);
    expect(onAdded).not.toHaveBeenCalled();
    expect(engine.row(2)).toBeUndefined();
  });

  it("is left alone when the dialog is cancelled", async () => {
    const user = userEvent.setup();
    const { engine, onClose, onAdded } = await addTheSame(user);

    await user.click(screen.getByRole("button", { name: "Cancel" }));

    expect(onClose).toHaveBeenCalledTimes(1);
    expect(onAdded).not.toHaveBeenCalled();
    expect(adds(engine)).toHaveLength(1);
  });

  it("is named by its number where its record cannot be read, and can still be added again", async () => {
    const user = userEvent.setup();
    const rendered = renderDialog();
    rendered.engine.add({ url: addressOf("a.zip") });
    rendered.engine.failNext("downloads.get", "internal", "internal error (reference 3)");

    fill(addressField(), addressOf("a.zip"));
    await user.click(screen.getByRole("button", { name: "Add download" }));

    expect(
      await screen.findByText(
        "It is download 1, whose record could not be read. internal error (reference 3) Nothing was added.",
      ),
    ).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Show it in the list" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Add it again" }));
    await waitFor(() => {
      expect(rendered.onAdded).toHaveBeenCalledTimes(1);
    });
  });
});

describe("a user and a password in the dialog that adds", () => {
  it("are typed into fields that are told not to be remembered, like every field of the dialog", () => {
    renderDialog();

    const dialog = screen.getByRole("dialog", { name: "Add a download" });
    expect(dialog.querySelector("form")).toHaveAttribute("autocomplete", "off");
    const fields = [...dialog.querySelectorAll("input:not([type=checkbox]), textarea")];
    expect(fields.length).toBeGreaterThanOrEqual(9);
    for (const field of fields) {
      expect(field, field.id).toHaveAttribute("autocomplete", "off");
    }
    expect(screen.getByLabelText("Password")).toHaveAttribute("type", "password");
  });

  it("go to the engine in the one request that adds, and are held by nothing of the page meanwhile", async () => {
    const user = userEvent.setup();
    const { engine, onAdded } = renderDialog();
    engine.add({ url: addressOf("a.zip") });

    fill(addressField(), addressOf("a.zip"));
    fill(screen.getByRole("textbox", { name: "User" }), "MARKED-USER");
    fill(screen.getByLabelText("Password"), "MARKED-PASSWORD");
    // The server is asked about the address, and is not told who asks.
    await user.click(folderField());
    await waitFor(() => {
      expect(engine.count("downloads.probe")).toBe(1);
    });

    // What is typed is in its field, and in nothing else of the document.
    expect(document.documentElement.outerHTML).not.toContain("MARKED-PASSWORD");
    expect(document.documentElement.outerHTML).not.toContain("MARKED-USER");

    // Asked about the address on record, and added again: each request carries them once.
    await user.click(screen.getByRole("button", { name: "Add download" }));
    await user.click(await screen.findByRole("button", { name: "Add it again" }));
    await waitFor(() => {
      expect(onAdded).toHaveBeenCalledTimes(1);
    });

    const carrying = engine.requests.filter((request) =>
      JSON.stringify(request.params).includes("MARKED-"),
    );
    expect(carrying.map((request) => request.method)).toEqual(["downloads.add", "downloads.add"]);
    expect(engine.credentialsGiven.get(2)).toEqual({
      user: "MARKED-USER",
      password: "MARKED-PASSWORD",
    });
    // No answer and no row carries them back.
    expect(JSON.stringify(onAdded.mock.calls)).not.toContain("MARKED-");
  });

  it("are gone with the dialog: one that is opened again holds nothing of the one before", async () => {
    const { again } = renderDialog();

    fill(addressField(), addressOf("a.zip"));
    fill(screen.getByRole("textbox", { name: "User" }), "MARKED-USER");
    fill(screen.getByLabelText("Password"), "MARKED-PASSWORD");
    fill(screen.getByRole("textbox", { name: "Name of the file" }), "MARKED-NAME");

    again({ opened: null });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(document.documentElement.outerHTML).not.toContain("MARKED-");
    expect(document.querySelectorAll("input, textarea")).toHaveLength(0);

    again({ opened: { address: "", note: null } });
    expect(addressField()).toHaveValue("");
    expect(screen.getByRole("textbox", { name: "User" })).toHaveValue("");
    expect(screen.getByLabelText("Password")).toHaveValue("");
    expect(screen.getByRole("textbox", { name: "Name of the file" })).toHaveValue("");
    for (const field of document.querySelectorAll<HTMLInputElement>("input, textarea")) {
      expect(field.value).not.toContain("MARKED-");
    }
  });
});
