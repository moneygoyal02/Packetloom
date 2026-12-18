import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { STALE_READ_INTERVAL_MS } from "../state/reader";
import { FakeEngine } from "../test/fakeEngine";
import { FakeClipboard, pageData, untilRead, type PageData } from "../test/pageData";
import { COLUMNS, shownColumns } from "./columns";
import { ROW_HEIGHT } from "./DownloadRow";
import { DownloadsView } from "./DownloadsView";
import { HEADER_HEIGHT } from "./DownloadsTable";

// The queues in the list (Phase 6, subphase 6F; docs/phase-6-plan.md, section 4.8): the list
// of one queue in the queue's order, the column of the queue, and the commands that move.

const TABLE_HEIGHT = HEADER_HEIGHT + 10 * ROW_HEIGHT;

/** An engine with a second queue, Night, idle, and three downloads in it, with the view on it. */
async function withNight(): Promise<PageData> {
  const engine = new FakeEngine();
  const data = pageData(engine);
  await data.connection.call("queues.create", { name: "Night", running: false });
  engine.seed(1, () => ({ file_name: "day.bin", state: "paused" }));
  engine.seed(3, (index) => ({ file_name: `night-${String(index + 1)}.bin`, queue: 2 }));
  await data.downloads.start();
  await untilRead(data.downloads);
  render(
    <DownloadsView
      downloads={data.downloads}
      columns={shownColumns(
        COLUMNS.map((column) => ({ ...column, shown: column.id !== "address" })),
      )}
      clipboard={new FakeClipboard()}
      tableHeight={TABLE_HEIGHT}
    />,
  );
  return data;
}

function names(): string[] {
  return screen
    .getAllByRole("row")
    .slice(1)
    .map((row) => within(row).getAllByRole("gridcell")[0]?.textContent ?? "");
}

function rowOf(name: string): HTMLElement {
  const row = screen.getByText(name).closest<HTMLElement>("[role=row]");
  if (row === null) {
    throw new Error(`no row says ${name}`);
  }
  return row;
}

/** A command that has no button of its own: the last button of the toolbar shows it. */
async function further(name: string): Promise<HTMLElement> {
  await userEvent.click(within(screen.getByRole("toolbar")).getByRole("button", { name: "More" }));
  return within(screen.getByRole("menu", { name: "More commands" })).getByRole("menuitem", {
    name,
  });
}

function requestsOf(engine: FakeEngine, method: string): Record<string, unknown>[] {
  return engine.requests
    .filter((request) => request.method === method)
    .map((request) => request.params as Record<string, unknown>);
}

function said(): (string | null)[] {
  return [...screen.getByRole("log").children].map((saying) => saying.textContent);
}

describe("the list of one queue", () => {
  it("is in the queue's order, the first of the queue first, under the queue's name, and its heads sort nothing", async () => {
    const { engine, downloads } = await withNight();
    expect(names()).toEqual(["night-3.bin", "night-2.bin", "night-1.bin", "day.bin"]);

    act(() => {
      downloads.list.setQuery({ group: "all", queue: 2 });
    });
    await untilRead(downloads);

    expect(screen.getByRole("grid", { name: "Downloads of the queue Night" })).toBeInTheDocument();
    expect(names()).toEqual(["night-1.bin", "night-2.bin", "night-3.bin"]);
    // Asked for by the queue and no sort: the engine gives the queue's order.
    expect(requestsOf(engine, "downloads.list").at(-1)).toEqual({
      queue: 2,
      offset: 0,
      length: 500,
    });
    for (const head of screen.getAllByRole("columnheader")) {
      expect(head).not.toHaveAttribute("aria-sort");
      expect(within(head).queryByRole("button")).not.toBeInTheDocument();
      expect(head).toHaveAttribute("title", "In the order of the queue");
    }
    // The column of the queue says the queue's name, and that it holds the download back.
    expect(within(rowOf("night-1.bin")).getAllByRole("gridcell").at(-1)).toHaveTextContent(
      "Night (idle)",
    );
    act(() => {
      downloads.list.setQuery({ queue: null });
    });
    await untilRead(downloads);
    expect(within(rowOf("day.bin")).getAllByRole("gridcell").at(-1)).toHaveTextContent(
      /^Downloads$/,
    );
    expect(screen.getByRole("columnheader", { name: "Added" })).toHaveAttribute(
      "aria-sort",
      "descending",
    );
  });

  it("is read again when a queue changes, at most twice a second, so that every row says afresh whether its queue holds it", async () => {
    const { engine, connection, downloads } = await withNight();
    act(() => {
      downloads.list.setQuery({ queue: 2 });
    });
    await untilRead(downloads);
    const lists = engine.count("downloads.list");
    const begun = Date.now();

    // The queue is started: a thousand words of it cost readings at the rate of the reader,
    // twice a second at the most, and the rows say that the queue holds them no more.
    await connection.call("queues.start", { ids: [2] });
    for (let turn = 0; turn < 999; turn += 1) {
      await connection.call("queues.update", { id: 2, priority: turn % 2 === 0 ? "low" : "high" });
    }
    await waitFor(() => {
      expect(within(rowOf("night-1.bin")).getAllByRole("gridcell").at(-1)).toHaveTextContent(
        /^Night$/,
      );
    });
    await new Promise((resolve) => {
      setTimeout(resolve, STALE_READ_INTERVAL_MS * 2);
    });
    await untilRead(downloads);
    const allowed = Math.ceil((Date.now() - begun) / STALE_READ_INTERVAL_MS) + 2;
    expect(engine.count("downloads.list") - lists).toBeLessThanOrEqual(allowed);
  });

  it("moves one download up, down, to the top and to the end, through the engine, and says so", async () => {
    const { engine, downloads } = await withNight();
    act(() => {
      downloads.list.setQuery({ queue: 2 });
    });
    await untilRead(downloads);

    await userEvent.click(rowOf("night-2.bin"));
    await userEvent.click(await further("Move up"));
    await waitFor(() => {
      expect(names()).toEqual(["night-2.bin", "night-1.bin", "night-3.bin"]);
    });
    expect(requestsOf(engine, "queues.reorder")).toEqual([{ id: 2, move: { download: 3, to: 0 } }]);
    expect(said()).toContain("night-2.bin moved up");

    // At the top, "Move up" and "Move to the top" do nothing, and say so.
    expect(await further("Move up")).toHaveAccessibleDescription(
      "Move up does nothing: the download is there already.",
    );
    await userEvent.keyboard("{Escape}");
    await userEvent.click(await further("Move to the end"));
    await waitFor(() => {
      expect(names()).toEqual(["night-1.bin", "night-3.bin", "night-2.bin"]);
    });
    expect(requestsOf(engine, "queues.reorder").at(-1)).toEqual({
      id: 2,
      move: { download: 3, to: 3 },
    });
    await userEvent.click(await further("Move to the top"));
    await waitFor(() => {
      expect(names()).toEqual(["night-2.bin", "night-1.bin", "night-3.bin"]);
    });
    await userEvent.click(await further("Move down"));
    await waitFor(() => {
      expect(names()).toEqual(["night-1.bin", "night-2.bin", "night-3.bin"]);
    });
    expect(said().at(-1)).toBe("night-2.bin moved down");
    await untilRead(downloads);
  });

  it("moves the selected downloads to the queue that is chosen, each to its end, and says so", async () => {
    const { engine, downloads } = await withNight();
    act(() => {
      downloads.list.setQuery({ queue: 2 });
    });
    await untilRead(downloads);
    const user = userEvent.setup();
    await user.click(rowOf("night-1.bin"));
    await user.keyboard("{Control>}");
    await user.click(rowOf("night-3.bin"));
    await user.keyboard("{/Control}");

    await user.click(await further("Move to queue…"));
    const question = screen.getByRole("dialog", { name: "Move 2 downloads to which queue?" });
    await user.click(within(question).getByRole("radio", { name: "Downloads" }));
    await user.click(within(question).getByRole("button", { name: "Move 2 downloads" }));

    await waitFor(() => {
      expect(names()).toEqual(["night-2.bin"]);
    });
    expect(requestsOf(engine, "downloads.update")).toEqual([
      { id: 2, queue: 1 },
      { id: 4, queue: 1 },
    ]);
    expect(said()).toContain("Moved 2 downloads to the queue Downloads.");
    expect(engine.row(2)).toMatchObject({ queue: 1, queue_position: 1 });
    expect(engine.row(4)).toMatchObject({ queue: 1, queue_position: 2 });
    await untilRead(downloads);
  });

  it("moves a row that is dragged onto another to that row's place, in the list of a queue and nowhere else", async () => {
    const { engine, downloads } = await withNight();
    // Outside the list of a queue the rows cannot be dragged.
    expect(rowOf("night-1.bin")).not.toHaveAttribute("draggable");
    act(() => {
      downloads.list.setQuery({ queue: 2 });
    });
    await untilRead(downloads);
    expect(rowOf("night-1.bin")).toHaveAttribute("draggable", "true");

    // The drag carries nothing: the page keeps the number of the download for itself.
    fireEvent.dragStart(rowOf("night-3.bin"));
    fireEvent.dragOver(rowOf("night-1.bin"));
    fireEvent.drop(rowOf("night-1.bin"));

    await waitFor(() => {
      expect(names()).toEqual(["night-3.bin", "night-1.bin", "night-2.bin"]);
    });
    expect(requestsOf(engine, "queues.reorder")).toEqual([{ id: 2, move: { download: 4, to: 0 } }]);
    expect(said()).toContain("night-3.bin moved to place 1");
    await untilRead(downloads);
  });

  it("holds the list to a category when one is chosen, and asks the engine for it", async () => {
    const { engine, downloads } = await withNight();
    engine.change(1, { category: 3 });
    act(() => {
      downloads.list.setQuery({ category: 3 });
    });
    await untilRead(downloads);

    expect(names()).toEqual(["day.bin"]);
    expect(requestsOf(engine, "downloads.list").at(-1)).toMatchObject({ category: 3 });
    // A download that leaves the category leaves the list.
    act(() => {
      engine.change(1, { category: 4 });
    });
    await waitFor(() => {
      expect(names()).toEqual([]);
    });
    expect(screen.getByText("No download is in this group.")).toBeInTheDocument();
  });
});
