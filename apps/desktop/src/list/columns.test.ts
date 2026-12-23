import type { ColumnSetting } from "@dlm/protocol";
import { describe, expect, it } from "vitest";

import {
  COLUMNS,
  FIRST_ORDER,
  MEDIA_COLUMNS,
  shownColumns,
  SORT_OF,
  sortAfter,
  withMediaColumns,
  type ColumnId,
} from "./columns";

const ids = (columns: readonly { id: ColumnId }[]) => columns.map((column) => column.id);

describe("the columns of the list", () => {
  it("are eleven, each once", () => {
    expect(ids(COLUMNS)).toEqual([
      "name",
      "size",
      "progress",
      "speed",
      "time_left",
      "state",
      "added",
      "completed",
      "connections",
      "address",
      "queue",
    ]);
  });

  it("are placed by the page while nothing is remembered: six are shown", () => {
    expect(ids(shownColumns(undefined))).toEqual([
      "name",
      "size",
      "progress",
      "speed",
      "time_left",
      "state",
    ]);
    expect(shownColumns([])).toEqual(shownColumns(undefined));
  });

  it("fit by themselves into the list of a window of the size the program opens with", () => {
    // The window is 960 wide; the groups beside the list take 192 of it, and the bar the list
    // is scrolled with takes up to 17.
    const room = 960 - 192 - 17;
    const wide = shownColumns(undefined).reduce((sum, column) => sum + column.width, 0);

    expect(wide).toBeLessThanOrEqual(room);
  });

  it("stand as they are remembered, with the columns that are not named behind them", () => {
    const remembered: ColumnSetting[] = [
      { id: "address", width: 200, shown: true },
      { id: "name", width: 120, shown: true },
      { id: "speed", width: 60, shown: false },
    ];

    expect(shownColumns(remembered)).toEqual([
      { id: "address", width: 200 },
      { id: "name", width: 120 },
      { id: "size", width: 80 },
      { id: "progress", width: 140 },
      { id: "time_left", width: 86 },
      { id: "state", width: 110 },
    ]);
  });

  it("pass over a column this version does not know, and one that is named twice", () => {
    const remembered = [
      { id: "category", width: 100, shown: true },
      { id: "name", width: 500, shown: true },
      { id: "name", width: 50, shown: false },
    ] as unknown as ColumnSetting[];

    const shown = shownColumns(remembered);

    expect(shown[0]).toEqual({ id: "name", width: 500 });
    expect(ids(shown)).not.toContain("category");
    expect(shown).toHaveLength(6);
  });

  it("bring a width inside what a setting may hold", () => {
    const shown = shownColumns([
      { id: "name", width: 3, shown: true },
      { id: "size", width: 99_999, shown: true },
      { id: "state", width: Number.NaN, shown: true },
      { id: "added", width: 140.6, shown: true },
    ]);

    expect(shown.slice(0, 4)).toEqual([
      { id: "name", width: 40 },
      { id: "size", width: 2000 },
      { id: "state", width: 40 },
      { id: "added", width: 141 },
    ]);
  });

  it("never leave the list without a column", () => {
    const hidden = COLUMNS.map((column) => ({ ...column, shown: false }));

    expect(shownColumns(hidden)).toEqual([{ id: "name", width: 244 }]);
  });
});

describe("the sort of the list", () => {
  it("has a key for five columns, which are the keys of the engine", () => {
    expect(SORT_OF).toEqual({
      name: "name",
      size: "size",
      state: "state",
      added: "added",
      completed: "completed",
    });
  });

  it("turns round when the head of the column it is sorted by is pressed", () => {
    expect(sortAfter({ sort: "name", order: "ascending" }, "name")).toEqual({
      sort: "name",
      order: "descending",
    });
    expect(sortAfter({ sort: "size", order: "descending" }, "size")).toEqual({
      sort: "size",
      order: "ascending",
    });
  });

  it("has its own order again, the newest first, when that head is pressed a third time", () => {
    expect(sortAfter({ sort: "name", order: "descending" }, "name")).toEqual({
      sort: "added",
      order: "descending",
    });
    expect(sortAfter({ sort: "size", order: "ascending" }, "size")).toEqual({
      sort: "added",
      order: "descending",
    });
  });

  it("goes back and forth between its two directions under the head of its own key", () => {
    expect(sortAfter({ sort: "added", order: "descending" }, "added")).toEqual({
      sort: "added",
      order: "ascending",
    });
    expect(sortAfter({ sort: "added", order: "ascending" }, "added")).toEqual({
      sort: "added",
      order: "descending",
    });
  });

  it("begins another key in its first direction: what is looked for stands first", () => {
    expect(sortAfter({ sort: "added", order: "ascending" }, "name")).toEqual({
      sort: "name",
      order: "ascending",
    });
    expect(sortAfter({ sort: "name", order: "ascending" }, "size")).toEqual({
      sort: "size",
      order: "descending",
    });
    expect(FIRST_ORDER).toEqual({
      name: "ascending",
      state: "ascending",
      size: "descending",
      added: "descending",
      completed: "descending",
    });
  });
});

describe("the columns of the views of media (Phase 8, subphase 8D)", () => {
  it("are four, placed after the name, which no setting remembers and none sorts", () => {
    expect(ids(MEDIA_COLUMNS)).toEqual(["title", "creator", "duration", "resolution"]);
    expect(ids(withMediaColumns(shownColumns(undefined)))).toEqual([
      "name",
      "title",
      "creator",
      "duration",
      "resolution",
      "size",
      "progress",
      "speed",
      "time_left",
      "state",
    ]);
    for (const column of MEDIA_COLUMNS) {
      expect(SORT_OF[column.id]).toBeUndefined();
    }
  });

  it("stand first where the name is not shown", () => {
    const withoutTheName: ColumnSetting[] = [
      { id: "name", width: 200, shown: false },
      { id: "state", width: 100, shown: true },
    ];
    expect(ids(withMediaColumns(shownColumns(withoutTheName)))).toEqual([
      "title",
      "creator",
      "duration",
      "resolution",
      "state",
      "size",
      "progress",
      "speed",
      "time_left",
    ]);
  });
});
