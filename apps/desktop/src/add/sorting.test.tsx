import type { DownloadSummary } from "@dlm/protocol";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { EngineConnection } from "../bridge/engine";
import { addressOf, engineWithAFolder, fill, FOLDER, recordsOf } from "../test/adding";
import type { FakeEngine } from "../test/fakeEngine";
import { AddDialog, type AddDialogProps } from "./AddDialog";
import { AddManyDialog, type AddManyDialogProps } from "./AddManyDialog";

// The queue and the category a download is given in the dialogs that add, the limit of its
// own, and the checksum file the engine fetches (Phase 6, subphase 6F; docs/phase-6-plan.md,
// section 4.8).

const FILMS = "E:\\Films";

/** An engine whose Video category has a folder of its own, and a second queue. */
async function engineWithFilms(): Promise<{ engine: FakeEngine; connection: EngineConnection }> {
  const engine = engineWithAFolder();
  const connection = new EngineConnection(engine, { name: "test", version: "1" });
  await connection.call("categories.update", { id: 2, folder: FILMS });
  await connection.call("queues.create", { name: "Night", running: false });
  return { engine, connection };
}

async function renderOne(change: Partial<AddDialogProps> = {}) {
  const { engine, connection } = await engineWithFilms();
  const onAdded = vi.fn<(row: DownloadSummary) => void>();
  const props: AddDialogProps = {
    opened: { address: "", note: null },
    connection,
    settings: engine.settings,
    info: engine.info,
    pickFolder: () => Promise.resolve(null),
    rememberFolder: () => Promise.resolve(),
    records: await recordsOf(connection),
    onAdded,
    onShow: vi.fn(),
    onClose: vi.fn(),
    ...change,
  };
  render(<AddDialog {...props} />);
  return { engine, connection, onAdded, user: userEvent.setup() };
}

async function renderMany() {
  const { engine, connection } = await engineWithFilms();
  const onAdded = vi.fn<(rows: readonly DownloadSummary[]) => void>();
  const props: AddManyDialogProps = {
    opened: { text: "", note: null },
    connection,
    settings: engine.settings,
    info: engine.info,
    pickFolder: () => Promise.resolve(null),
    rememberFolder: () => Promise.resolve(),
    records: await recordsOf(connection),
    onAdded,
    onClose: vi.fn(),
  };
  render(<AddManyDialog {...props} />);
  return { engine, connection, onAdded, user: userEvent.setup() };
}

function addressField(): HTMLInputElement {
  return screen.getByRole("textbox", { name: "Address" });
}

function folderField(): HTMLInputElement {
  return screen.getByRole("textbox", { name: "Folder" });
}

function queueField(): HTMLSelectElement {
  return screen.getByRole("combobox", { name: "Queue" });
}

function categoryField(): HTMLSelectElement {
  return screen.getByRole("combobox", { name: "Category" });
}

/** The options of the one request that added, as the engine received them. */
function optionsGiven(engine: FakeEngine): Record<string, unknown> | undefined {
  const request = engine.requests.find((one) => one.method === "downloads.add");
  return (request?.params as { options?: Record<string, unknown> } | undefined)?.options;
}

describe("the queue and the category in the dialog for one address", () => {
  it("begin as the default queue and the engine's own decision, and say which category the server's answer proposes", async () => {
    const { user } = await renderOne();
    expect(queueField()).toHaveValue("");
    expect(
      within(queueField())
        .getAllByRole("option")
        .map((option) => option.textContent),
    ).toEqual(["Downloads (the default queue)", "Night (idle)"]);
    expect(categoryField()).toHaveValue("");
    expect(
      within(categoryField())
        .getAllByRole("option")
        .map((option) => option.textContent),
    ).toEqual([
      "As the name or the kind of the file decides",
      "Documents",
      "Video",
      "Audio",
      "Images",
      "Archives",
      "Programs",
    ]);
    expect(screen.queryByText(/^Proposed by/)).not.toBeInTheDocument();

    await user.click(addressField());
    await user.paste(addressOf("holiday.mp4"));

    expect(
      await screen.findByText("Proposed by the name or the kind of the file: Video."),
    ).toBeInTheDocument();
    // The folder of the proposed category is shown, and said to be its.
    expect(folderField()).toHaveValue(FILMS);
    expect(screen.getByText(/This is the folder of the category Video/)).toBeInTheDocument();
    expect(categoryField()).toHaveValue("");
  });

  it("names the folder it showed and no category in the request when the engine's decision was left as it is", async () => {
    const { engine, user, onAdded } = await renderOne();
    await user.click(addressField());
    await user.paste(addressOf("holiday.mp4"));
    await screen.findByText(/Proposed by/);

    await user.click(screen.getByRole("button", { name: "Add download" }));

    await waitFor(() => {
      expect(onAdded).toHaveBeenCalled();
    });
    expect(optionsGiven(engine)).toEqual({ folder: FILMS });
    expect(engine.row(1)).toMatchObject({ folder: FILMS, category: 2, queue: 1 });
  });

  it("sends the queue and the category that are chosen, and follows the chosen category's folder until the user types one", async () => {
    const { engine, user, onAdded } = await renderOne();
    await user.click(addressField());
    await user.paste(addressOf("notes.txt"));
    expect(
      await screen.findByText(/Proposed by the name or the kind of the file: Documents/),
    ).toBeInTheDocument();
    expect(folderField()).toHaveValue(FOLDER);

    await user.selectOptions(categoryField(), "Video");
    expect(folderField()).toHaveValue(FILMS);
    await user.selectOptions(queueField(), "Night (idle)");
    fill(folderField(), "E:\\Elsewhere");
    await user.selectOptions(categoryField(), "Documents");
    // The user's own folder stays, whatever category is chosen after it.
    expect(folderField()).toHaveValue("E:\\Elsewhere");
    expect(screen.queryByText(/This is the folder of the category/)).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Add download" }));

    await waitFor(() => {
      expect(onAdded).toHaveBeenCalled();
    });
    expect(optionsGiven(engine)).toEqual({ folder: "E:\\Elsewhere", queue: 2, category: 1 });
    expect(engine.row(1)).toMatchObject({ queue: 2, category: 1, held_by_queue: true });
  });

  it("says that no category matches where the server's answer proposes none", async () => {
    const { user } = await renderOne();
    await user.click(addressField());
    await user.paste(addressOf("thing.xyz"));

    expect(
      await screen.findByText("No category matches the name or the kind of the file."),
    ).toBeInTheDocument();
    expect(folderField()).toHaveValue(FOLDER);
  });

  it("sends the limit of the download's own, typed with its unit under the further options", async () => {
    const { engine, user, onAdded } = await renderOne();
    await user.click(addressField());
    await user.paste(addressOf("big.iso"));
    await user.click(screen.getByText("More options"));
    await user.type(screen.getByRole("textbox", { name: "Speed limit of this download" }), "2");
    await user.selectOptions(screen.getByRole("combobox", { name: "Unit of the limit" }), "MiB/s");

    await user.click(screen.getByRole("button", { name: "Add download" }));

    await waitFor(() => {
      expect(onAdded).toHaveBeenCalled();
    });
    expect(optionsGiven(engine)).toMatchObject({ speed_limit: 2 * 1024 * 1024 });
  });

  it("fetches a checksum file through the engine into the field for its text, and says what the engine answers where it has none", async () => {
    const { engine, user } = await renderOne();
    const list = `${"ab".repeat(32)}  ubuntu.iso\n`;
    engine.serverHasChecksumFile(addressOf("SHA256SUMS"), list);
    await user.click(screen.getByText("More options"));
    const button = screen.getByRole("button", { name: "Fetch a checksum file" });
    const addressOfTheFile = screen.getByRole("textbox", { name: "Address of the checksum file" });
    const textOfTheFile = screen.getByRole("textbox", { name: "Or the text of a checksum file" });

    await user.click(button);
    expect(screen.getByText("Give the address of the checksum file first.")).toBeInTheDocument();

    // The text the server has, into the field, with its length said.
    await user.type(addressOfTheFile, addressOf("SHA256SUMS"));
    await user.click(button);
    expect(await screen.findByText("Fetched 77 B of text.")).toBeInTheDocument();
    expect(textOfTheFile).toHaveValue(list);
    expect(engine.requests.filter((one) => one.method === "downloads.fetch_checksum")).toEqual([
      { method: "downloads.fetch_checksum", params: { url: addressOf("SHA256SUMS") } },
    ]);

    // A file the server does not have: the dialog says so in the engine's words, and the
    // text it had stays.
    fill(addressOfTheFile, addressOf("MD5SUMS"));
    await user.click(button);
    expect(
      await screen.findByText(
        "The checksum file could not be fetched. the file does not exist (404)",
      ),
    ).toBeInTheDocument();
    expect(textOfTheFile).toHaveValue(list);

    // An engine of an earlier build, which does not serve the word: the same, in its words.
    engine.notServed.add("downloads.fetch_checksum");
    fill(addressOfTheFile, addressOf("SHA256SUMS"));
    await user.click(button);
    expect(
      await screen.findByText(
        "The checksum file could not be fetched. this engine build does not serve downloads.fetch_checksum",
      ),
    ).toBeInTheDocument();
    expect(textOfTheFile).toHaveValue(list);
  });
});

describe("the queue and the category in the dialog for many addresses", () => {
  it("are chosen once for all, and the chosen category's folder is shown and named", async () => {
    const { engine, user, onAdded } = await renderMany();
    fill(
      screen.getByRole("textbox", { name: "Addresses" }),
      `${addressOf("a.mp4")}\n${addressOf("b.mkv")}\n`,
    );
    await user.selectOptions(categoryField(), "Video");
    expect(folderField()).toHaveValue(FILMS);
    await user.selectOptions(queueField(), "Night (idle)");

    await user.click(screen.getByRole("button", { name: "Check 2 addresses" }));
    await user.click(await screen.findByRole("button", { name: "Add 2 downloads" }));

    await waitFor(() => {
      expect(onAdded).toHaveBeenCalled();
    });
    const batch = engine.requests.find(
      (one) =>
        one.method === "downloads.add_batch" &&
        !(one.params as { check_only?: boolean }).check_only,
    );
    expect((batch?.params as { options: unknown }).options).toEqual({
      folder: FILMS,
      queue: 2,
      category: 2,
    });
  });
});
