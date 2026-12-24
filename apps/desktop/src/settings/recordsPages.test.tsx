import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect } from "react";
import { describe, expect, it, vi } from "vitest";
import { useStore } from "zustand";

import { EngineConnection } from "../bridge/engine";
import { createAppStore, type AppStore } from "../state/appStore";
import { DownloadsData } from "../state/downloadsData";
import { ManualVisibility } from "../state/visibility";
import { FakeEngine } from "../test/fakeEngine";
import { startsNow } from "./SchedulesPage";
import { SettingsDialog, type Page } from "./SettingsDialog";

// The pages of the queues, the schedules and the categories, and the speed limit of the
// Connections page (Phase 6, subphase 6F; docs/phase-6-plan.md, section 4.8).

function Harness({
  store,
  connection,
  records,
  shown,
}: {
  store: AppStore;
  connection: EngineConnection;
  records: DownloadsData;
  shown: Page | null;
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
      pickFolder={() => Promise.resolve("E:\\Films")}
      onReload={() => Promise.resolve()}
      connection={connection}
      records={records}
      onClose={() => undefined}
    />
  );
}

async function renderPage(page: Page, engine = new FakeEngine()) {
  const connection = new EngineConnection(engine, { name: "test", version: "1" });
  const store = createAppStore(connection);
  const records = new DownloadsData(connection, new ManualVisibility(true));
  await records.start();
  render(<Harness store={store} connection={connection} records={records} shown={page} />);
  await screen.findByRole("tab", { name: "General" });
  return { engine, connection, store, records, user: userEvent.setup() };
}

function page() {
  return within(screen.getByRole("tabpanel"));
}

/** The form of one record, by the name of its group. */
function formOf(name: string) {
  return within(page().getByRole("group", { name }));
}

function requestsOf(engine: FakeEngine, method: string): Record<string, unknown>[] {
  return engine.requests
    .filter((request) => request.method === method)
    .map((request) => request.params as Record<string, unknown>);
}

/** An engine that lists none of the capabilities of Phase 6. */
function engineOfPhase5B(): FakeEngine {
  const engine = new FakeEngine();
  engine.info = { ...engine.info, capabilities: ["settings", "downloads"] };
  return engine;
}

describe("the page of the queues", () => {
  it("shows each queue with its words and counts, and adds one with the form below them", async () => {
    const seeded = new FakeEngine();
    seeded.seed(1, () => ({ state: "downloading" }));
    seeded.seed(1, () => ({ state: "queued" }));
    const { engine, user } = await renderPage("queues", seeded);

    const downloads = formOf("Downloads");
    await waitFor(() => {
      expect(downloads.getByText(/Running\. 1 waiting, 1 at work, 2 in all\./)).toBeInTheDocument();
    });
    // The counts follow the downloads: a download that is added is counted in a moment.
    act(() => {
      engine.add({ state: "queued" });
    });
    await waitFor(() => {
      expect(downloads.getByText(/2 waiting, 1 at work, 3 in all/)).toBeInTheDocument();
    });
    expect(downloads.getByText(/cannot be disabled or removed/)).toBeInTheDocument();
    // One sentence in one text, for a screen reader and for a test that reads the texts of
    // the group one by one (the end-to-end script).
    const said = downloads.getByText(/^Running\. 2 waiting, 1 at work, 3 in all\. The queue/);
    expect(said.childNodes).toHaveLength(1);
    expect(downloads.getByRole("checkbox", { name: "Enabled" })).toBeDisabled();
    expect(downloads.queryByRole("button", { name: "Remove" })).not.toBeInTheDocument();

    const adding = formOf("Add a queue");
    await user.type(adding.getByRole("textbox", { name: "Name" }), "Night");
    await user.click(adding.getByRole("radio", { name: "Low" }));
    await user.click(adding.getByRole("button", { name: "Add: add a queue" }));

    expect(await screen.findByRole("group", { name: "Night" })).toBeInTheDocument();
    expect(requestsOf(engine, "queues.create")).toEqual([{ name: "Night", priority: "low" }]);
    expect(adding.getByRole("textbox", { name: "Name" })).toHaveValue("");
    expect(adding.getByRole("status")).toHaveTextContent("Saved.");
  });

  it("saves what changed of a queue with its button, and says what the engine refused", async () => {
    const { engine, connection, user } = await renderPage("queues");
    await connection.call("queues.create", { name: "Night" });
    const night = await screen.findByRole("group", { name: "Night" });
    const form = within(night);

    await user.clear(form.getByRole("spinbutton", { name: "Downloads at work at once, at most" }));
    await user.type(
      form.getByRole("spinbutton", { name: "Downloads at work at once, at most" }),
      "2",
    );
    await user.type(form.getByRole("spinbutton", { name: "Speed limit of the queue" }), "512");
    await user.click(form.getByRole("button", { name: "Save the queue Night" }));

    await waitFor(() => {
      expect(form.getByRole("status")).toHaveTextContent("Saved.");
    });
    expect(requestsOf(engine, "queues.update")).toEqual([
      { id: 2, max_active: 2, speed_limit: 512 * 1024 },
    ]);

    // A name another queue has is refused, and the page says so in the engine's words.
    await user.clear(form.getByRole("textbox", { name: "Name" }));
    await user.type(form.getByRole("textbox", { name: "Name" }), "Downloads");
    await user.click(form.getByRole("button", { name: "Save the queue Night" }));
    expect(await form.findByRole("alert")).toHaveTextContent(
      'Not saved. a queue is called "Downloads" already',
    );
  });

  it("starts and stops a queue, enables and disables it, each at once", async () => {
    const { engine, connection, user } = await renderPage("queues");
    await connection.call("queues.create", { name: "Night" });
    const form = within(await screen.findByRole("group", { name: "Night" }));

    await user.click(form.getByRole("button", { name: "Stop" }));
    await waitFor(() => {
      expect(form.getByText(/^Idle\./)).toBeInTheDocument();
    });
    expect(requestsOf(engine, "queues.stop")).toEqual([{ ids: [2] }]);
    await user.click(form.getByRole("button", { name: "Start" }));
    await waitFor(() => {
      expect(form.getByText(/^Running\./)).toBeInTheDocument();
    });
    await user.click(form.getByRole("checkbox", { name: "Enabled" }));
    await waitFor(() => {
      expect(form.getByRole("checkbox", { name: "Enabled" })).not.toBeChecked();
    });
    expect(requestsOf(engine, "queues.update")).toEqual([{ id: 2, enabled: false }]);
  });

  it("asks where the downloads go before a queue that holds any is removed", async () => {
    const { engine, connection, user } = await renderPage("queues");
    await connection.call("queues.create", { name: "Night" });
    engine.add({ queue: 2 });
    const form = within(await screen.findByRole("group", { name: "Night" }));

    await user.click(form.getByRole("button", { name: "Remove" }));
    const question = within(form.getByRole("alertdialog", { name: "Remove the queue Night?" }));
    expect(question.getByText(/holds 1 download/)).toBeInTheDocument();
    expect(question.getByRole("combobox", { name: "Move its downloads to" })).toHaveValue("1");
    await user.click(question.getByRole("button", { name: "Remove" }));

    await waitFor(() => {
      expect(screen.queryByRole("group", { name: "Night" })).not.toBeInTheDocument();
    });
    expect(requestsOf(engine, "queues.delete")).toEqual([{ id: 2, move_to: 1 }]);
    expect(engine.row(1)?.queue).toBe(1);
  });

  it("says that the engine serves no queues where it lists none", async () => {
    await renderPage("queues", engineOfPhase5B());

    expect(page().getByText("This engine serves no queues.")).toBeInTheDocument();
    expect(page().queryByRole("group")).not.toBeInTheDocument();
  });
});

describe("the page of the schedules", () => {
  it("adds a schedule from its form, and shows it with the next moments the engine computes", async () => {
    const { engine, user } = await renderPage("schedules");
    expect(page().getByText("No schedule is on record.")).toBeInTheDocument();
    const adding = formOf("Add a schedule");

    await user.type(adding.getByRole("textbox", { name: "Name" }), "Nights");
    await user.type(adding.getByRole("textbox", { name: "Start" }), "23:00");
    await user.type(adding.getByRole("textbox", { name: "Stop" }), "06:30");
    await user.click(adding.getByRole("radio", { name: "On these days" }));
    await user.click(adding.getByRole("checkbox", { name: "Friday" }));
    await user.click(adding.getByRole("checkbox", { name: "Saturday" }));
    await user.click(adding.getByRole("checkbox", { name: "Downloads" }));
    await user.type(
      adding.getByRole("spinbutton", { name: "Speed limit while the window lasts" }),
      "4",
    );
    await user.selectOptions(adding.getByRole("combobox", { name: "Unit of the limit" }), "MiB/s");
    await user.selectOptions(
      adding.getByRole("combobox", { name: "Mode while the window lasts" }),
      "Performance",
    );
    await user.click(adding.getByRole("radio", { name: "Quit the program" }));
    await user.click(adding.getByRole("button", { name: "Add: add a schedule" }));

    const nights = within(await screen.findByRole("group", { name: "Nights" }));
    expect(requestsOf(engine, "schedules.create")).toEqual([
      {
        name: "Nights",
        start: "23:00",
        stop: "06:30",
        recurrence: { kind: "weekly", days: ["friday", "saturday"] },
        queues: [1],
        on_start: { speed_limit: 4 * 1024 * 1024, mode: "performance" },
        on_complete: "quit_app",
        enabled: true,
      },
    ]);
    const moments = nights.getByText(/^Next start: \d{4}-\d{2}-\d{2} 23:00/);
    expect(moments).toBeInTheDocument();
    expect(moments.textContent).toMatch(/^Next start: \S+ \S+ Next stop: \S+ \S+$/);
    expect(moments.childNodes).toHaveLength(1);
    expect(nights.getByRole("textbox", { name: "Stop" })).toHaveValue("06:30");
    expect(nights.getByRole("checkbox", { name: "Saturday" })).toBeChecked();
    expect(nights.getByText(/Sleep and shutdown are not offered/)).toBeInTheDocument();
  });

  it("says what is wrong with the form before the engine is asked", async () => {
    const { engine, user } = await renderPage("schedules");
    const adding = formOf("Add a schedule");

    await user.click(adding.getByRole("button", { name: "Add: add a schedule" }));
    expect(adding.getByRole("alert")).toHaveTextContent("Type a name first.");
    await user.type(adding.getByRole("textbox", { name: "Name" }), "Nights");
    await user.type(adding.getByRole("textbox", { name: "Start" }), "eleven");
    await user.click(adding.getByRole("button", { name: "Add: add a schedule" }));
    expect(adding.getByRole("alert")).toHaveTextContent(/The start is not a time/);
    await user.clear(adding.getByRole("textbox", { name: "Start" }));
    await user.type(adding.getByRole("textbox", { name: "Start" }), "23:00");
    await user.click(adding.getByRole("button", { name: "Add: add a schedule" }));
    expect(adding.getByRole("alert")).toHaveTextContent("Choose at least one queue.");
    expect(engine.count("schedules.create")).toBe(0);
  });

  it("saves a change with the button, takes the stop away by name, and removes a schedule on a second word", async () => {
    const { engine, connection, user } = await renderPage("schedules");
    await connection.call("schedules.create", {
      name: "Nights",
      start: "23:00",
      stop: "06:30",
      recurrence: { kind: "daily" },
      queues: [1],
    });
    const nights = within(await screen.findByRole("group", { name: "Nights" }));

    await user.clear(nights.getByRole("textbox", { name: "Stop" }));
    await user.click(nights.getByRole("checkbox", { name: "Enabled" }));
    await user.click(nights.getByRole("button", { name: "Save the schedule Nights" }));
    await waitFor(() => {
      expect(nights.getByRole("status")).toHaveTextContent("Saved.");
    });
    expect(requestsOf(engine, "schedules.update")).toEqual([
      {
        id: 1,
        name: "Nights",
        start: "23:00",
        recurrence: { kind: "daily" },
        queues: [1],
        on_start: {},
        on_complete: "none",
        enabled: false,
        clear: ["stop"],
      },
    ]);
    expect(nights.getByText(/Does not fire again/)).toBeInTheDocument();

    await user.click(nights.getByRole("button", { name: "Remove" }));
    await user.click(
      within(nights.getByRole("alertdialog", { name: "Remove the schedule Nights?" })).getByRole(
        "button",
        { name: "Remove" },
      ),
    );
    await waitFor(() => {
      expect(screen.queryByRole("group", { name: "Nights" })).not.toBeInTheDocument();
    });
    expect(requestsOf(engine, "schedules.delete")).toEqual([{ id: 1 }]);
  });

  it("says 'starts now' of a schedule whose start has passed today and whose window is open", async () => {
    // The clock is held at noon, so that an hour before now is still today: run in the first
    // hour of a day, this test found "an hour ago" on the day before (the closing run of
    // Phase 8, subphase 8H, at 00:17). Only the date is faked; the timers stay real for the
    // user's typing.
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 5, 15, 12, 0, 0));
    try {
      const { user } = await renderPage("schedules");
      const adding = formOf("Add a schedule");
      const now = new Date();
      const earlier = new Date(now.getTime() - 60 * 60 * 1000);
      const clock = (moment: Date) =>
        `${String(moment.getHours()).padStart(2, "0")}:${String(moment.getMinutes()).padStart(2, "0")}`;

      await user.type(adding.getByRole("textbox", { name: "Start" }), clock(earlier));
      expect(adding.getByText(/^Starts now/)).toHaveAttribute("role", "status");
      expect(
        adding.getByText(/it ends when the schedule's queues have nothing left to do/),
      ).toBeInTheDocument();

      // With a stop that has passed as well, the window is closed and nothing starts now.
      const stopped = new Date(now.getTime() - 30 * 60 * 1000);
      await user.type(adding.getByRole("textbox", { name: "Stop" }), clock(stopped));
      expect(adding.queryByText(/^Starts now/)).not.toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it("says that the engine serves no schedules where it lists none", async () => {
    await renderPage("schedules", engineOfPhase5B());
    expect(page().getByText("This engine serves no schedules.")).toBeInTheDocument();
  });
});

describe("whether a schedule starts now (docs/roadmap.md, D106)", () => {
  // A Wednesday at 14:30.
  const now = new Date(2026, 11, 16, 14, 30);
  const daily = { kind: "daily" as const, days: [], enabled: true, stop: "" };

  it("holds for a daily schedule whose start has passed, until its stop", () => {
    expect(startsNow({ ...daily, start: "09:00" }, now)).toBe(true);
    expect(startsNow({ ...daily, start: "14:30" }, now)).toBe(true);
    expect(startsNow({ ...daily, start: "14:31" }, now)).toBe(false);
    expect(startsNow({ ...daily, start: "09:00", stop: "15:00" }, now)).toBe(true);
    expect(startsNow({ ...daily, start: "09:00", stop: "14:00" }, now)).toBe(false);
    // A window that runs past midnight is open all afternoon.
    expect(startsNow({ ...daily, start: "09:00", stop: "02:00" }, now)).toBe(true);
  });

  it("holds for a weekly schedule only on one of its days, and never for one that is disabled or fires once", () => {
    const weekly = { ...daily, kind: "weekly" as const, start: "09:00" };
    expect(startsNow({ ...weekly, days: ["wednesday"] }, now)).toBe(true);
    expect(startsNow({ ...weekly, days: ["thursday"] }, now)).toBe(false);
    expect(startsNow({ ...daily, start: "09:00", enabled: false }, now)).toBe(false);
    expect(startsNow({ ...daily, kind: "once", start: "2026-12-16 09:00" }, now)).toBe(false);
    expect(startsNow({ ...daily, start: "nine" }, now)).toBe(false);
  });
});

describe("the page of the categories", () => {
  it("shows the six that came with the program, which can be changed and not removed, and adds one", async () => {
    const { engine, user } = await renderPage("categories");
    const video = formOf("Video");
    expect(video.getByText(/Came with the program/)).toBeInTheDocument();
    expect(video.queryByRole("button", { name: "Remove" })).not.toBeInTheDocument();
    expect(video.getByRole("textbox", { name: "Endings of file names" })).toHaveValue(
      "mp4 mkv webm avi mov wmv flv m4v mpg mpeg ts",
    );
    expect(
      page().getByText(/Nothing is moved or renamed after the first byte/),
    ).toBeInTheDocument();

    await user.click(video.getByRole("button", { name: "Choose…" }));
    expect(video.getByRole("textbox", { name: "Folder" })).toHaveValue("E:\\Films");
    await user.type(video.getByRole("textbox", { name: "Endings of file names" }), " OGV");
    // A brace that opens is typed as two: to the keyboard of the test one opens a key by name.
    await user.type(video.getByRole("textbox", { name: "Rule for the name" }), "{{date} {{name}");
    await user.selectOptions(
      video.getByRole("combobox", { name: "When a file of that name is there" }),
      "Give the new file another name",
    );
    await user.click(video.getByRole("button", { name: "Save the category Video" }));
    await waitFor(() => {
      expect(video.getByRole("status")).toHaveTextContent("Saved.");
    });
    expect(requestsOf(engine, "categories.update")).toEqual([
      {
        id: 2,
        folder: "E:\\Films",
        extensions: [
          "mp4",
          "mkv",
          "webm",
          "avi",
          "mov",
          "wmv",
          "flv",
          "m4v",
          "mpg",
          "mpeg",
          "ts",
          "ogv",
        ],
        name_rule: "{date} {name}",
        conflict_policy: "rename",
      },
    ]);

    const adding = formOf("Add a category");
    await user.type(adding.getByRole("textbox", { name: "Name" }), "Papers");
    await user.type(adding.getByRole("textbox", { name: "Endings of file names" }), "tex bib");
    await user.click(adding.getByRole("button", { name: "Add: add a category" }));
    const papers = within(await screen.findByRole("group", { name: "Papers" }));
    expect(requestsOf(engine, "categories.create")).toEqual([
      { name: "Papers", extensions: ["tex", "bib"], mime_prefixes: [] },
    ]);
    expect(papers.getByRole("button", { name: "Remove" })).toBeInTheDocument();
  });

  it("says in the engine's words why an ending is refused, and removes a category of the user's on a second word", async () => {
    const { engine, connection, user } = await renderPage("categories");
    await connection.call("categories.create", { name: "Papers", extensions: ["tex"] });
    const papers = within(await screen.findByRole("group", { name: "Papers" }));

    await user.type(papers.getByRole("textbox", { name: "Endings of file names" }), " pdf");
    await user.click(papers.getByRole("button", { name: "Save the category Papers" }));
    expect(await papers.findByRole("alert")).toHaveTextContent(/Not saved\. .*pdf.*Documents/);

    await user.click(papers.getByRole("button", { name: "Remove" }));
    await user.click(
      within(papers.getByRole("alertdialog", { name: "Remove the category Papers?" })).getByRole(
        "button",
        { name: "Remove" },
      ),
    );
    await waitFor(() => {
      expect(screen.queryByRole("group", { name: "Papers" })).not.toBeInTheDocument();
    });
    expect(requestsOf(engine, "categories.delete")).toEqual([{ id: 7 }]);
  });

  it("says that the engine serves no categories where it lists none", async () => {
    await renderPage("categories", engineOfPhase5B());
    expect(page().getByText("This engine serves no categories.")).toBeInTheDocument();
  });
});

describe("the speed limit for everything, on the Connections page", () => {
  it("is typed with its unit and saved with its button, and taken away by its own", async () => {
    const { engine, user } = await renderPage("connections");
    const group = within(page().getByRole("group", { name: "Speed limit for everything" }));
    expect(group.getByText(/^No limit:/)).toBeInTheDocument();

    await user.type(group.getByRole("spinbutton", { name: "At most" }), "2");
    await user.selectOptions(group.getByRole("combobox", { name: "Unit of the limit" }), "MiB/s");
    await user.click(group.getByRole("button", { name: "Save the speed limit" }));

    await waitFor(() => {
      expect(
        group.getByText("At most 2.0 MiB/s for all downloads together, by your setting."),
      ).toBeInTheDocument();
    });
    expect(requestsOf(engine, "settings.set")).toEqual([
      { engine: { speed_limit: 2 * 1024 * 1024 } },
    ]);
    await user.click(group.getByRole("button", { name: "No limit" }));
    await waitFor(() => {
      expect(group.getByText(/^No limit:/)).toBeInTheDocument();
    });
    expect(requestsOf(engine, "settings.set").at(-1)).toEqual({
      engine: { clear: ["speed_limit"] },
    });
    expect(group.getByRole("spinbutton", { name: "At most" })).toHaveValue(null);
  });

  it("refuses a limit that is no number before the engine is asked", async () => {
    const { engine, user } = await renderPage("connections");
    const group = within(page().getByRole("group", { name: "Speed limit for everything" }));

    await user.click(group.getByRole("button", { name: "Save the speed limit" }));

    expect(group.getByRole("alert")).toHaveTextContent("Type a number first, at least 8 KiB/s.");
    expect(engine.count("settings.set")).toBe(0);
  });

  it("is not offered by an engine that serves no limits", async () => {
    await renderPage("connections", engineOfPhase5B());
    expect(page().getByText("This engine serves no speed limits.")).toBeInTheDocument();
    expect(
      page().queryByRole("group", { name: "Speed limit for everything" }),
    ).not.toBeInTheDocument();
  });
});

describe("the settings dialog", () => {
  it("opens on the page it is asked for", async () => {
    await renderPage("categories");
    expect(screen.getByRole("tab", { name: "Categories" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(screen.getByRole("tabpanel")).toHaveAccessibleName("Categories");
  });

  it("reads the records again when a page of them is shown", async () => {
    const { engine, connection, user } = await renderPage("general");
    const lists = engine.count("queues.list");
    await act(async () => {
      await connection.call("queues.create", { name: "Night" });
    });

    await user.click(screen.getByRole("tab", { name: "Queues" }));

    expect(await screen.findByRole("group", { name: "Night" })).toBeInTheDocument();
    expect(engine.count("queues.list")).toBeGreaterThanOrEqual(lists + 1);
  });
});
