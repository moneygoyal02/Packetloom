import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect } from "react";
import { describe, expect, it } from "vitest";
import { useStore } from "zustand";

import { EngineConnection } from "../bridge/engine";
import { createAppStore, type AppStore } from "../state/appStore";
import { DownloadsData } from "../state/downloadsData";
import { ManualVisibility } from "../state/visibility";
import { FakeEngine, statsSample } from "../test/fakeEngine";
import { SettingsDialog } from "./SettingsDialog";

function Harness({
  store,
  connection,
  records,
  visibility,
}: {
  store: AppStore;
  connection: EngineConnection;
  records: DownloadsData;
  visibility: ManualVisibility;
}) {
  const settings = useStore(store, (state) => state.settings);
  const error = useStore(store, (state) => state.settingsError);
  const engine = useStore(store, (state) => state.engine);
  useEffect(() => {
    void store.getState().start();
  }, [store]);
  return (
    <SettingsDialog
      shown="resources"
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
      visibility={visibility}
      onClose={() => undefined}
    />
  );
}

async function renderResources(engine = new FakeEngine()) {
  const connection = new EngineConnection(engine, { name: "test", version: "1" });
  const store = createAppStore(connection);
  const visibility = new ManualVisibility(true);
  const records = new DownloadsData(connection, visibility);
  await records.start();
  render(
    <Harness store={store} connection={connection} records={records} visibility={visibility} />,
  );
  await screen.findByRole("tab", { name: "Resources" });
  return { engine, visibility };
}

describe("the monitor of the Resources page", () => {
  it("follows the engine's samples while it is open and the window can be seen, and not otherwise", async () => {
    const { engine, visibility } = await renderResources();
    const user = userEvent.setup();
    // Closed: nothing is asked for.
    expect(engine.followsStats()).toBe(false);
    expect(engine.statsAsked).toBe(0);
    await user.click(screen.getByText("Monitor"));
    await waitFor(() => {
      expect(engine.followsStats()).toBe(true);
    });
    expect(await screen.findByRole("status")).toHaveTextContent("Waiting for the first sample.");
    // A sample arrives: the table says it, each row a text.
    act(() => {
      engine.statsSaid(
        statsSample({
          interval_ms: 1_000,
          processor_tenths: 12,
          connections: 3,
          downloads_active: 1,
          downloads_waiting: 2,
        }),
      );
    });
    const table = await screen.findByRole("table", { name: "The engine at this moment" });
    expect(within(table).getByRole("row", { name: /Processor, of one/ })).toHaveTextContent(
      "1.2 %",
    );
    expect(within(table).getByRole("row", { name: /Connections/ })).toHaveTextContent("3");
    expect(
      within(table).getByRole("row", { name: /Downloads at work, waiting/ }),
    ).toHaveTextContent("1, 2");
    expect(within(table).getByRole("row", { name: /Graphics processor/ })).toHaveTextContent(
      "unavailable",
    );
    expect(within(table).getByRole("row", { name: /Memory, private/ })).toHaveTextContent(
      "8.6 MiB",
    );
    expect(screen.getByLabelText("Processor over the last samples, newest last")).toHaveTextContent(
      "1.2",
    );
    // The window is hidden: the samples are not asked for; back, they are again.
    act(() => {
      visibility.set(false);
    });
    await waitFor(() => {
      expect(engine.followsStats()).toBe(false);
    });
    expect(
      screen.getByText("The window cannot be seen: no sample is asked for until it is back."),
    ).toBeInTheDocument();
    act(() => {
      visibility.set(true);
    });
    await waitFor(() => {
      expect(engine.followsStats()).toBe(true);
    });
    // The fold closes: the listener goes with it.
    await user.click(screen.getByText("Monitor"));
    await waitFor(() => {
      expect(engine.followsStats()).toBe(false);
    });
    // The page never polls: no one-shot sample was asked for by it.
    expect(engine.statsAsked).toBe(0);
  });

  it("says a sample without a rate as not over a second yet", async () => {
    const { engine } = await renderResources();
    const user = userEvent.setup();
    await user.click(screen.getByText("Monitor"));
    await waitFor(() => {
      expect(engine.followsStats()).toBe(true);
    });
    act(() => {
      // A sample with no interval: a one-shot's shape, which the engine never sends under the
      // topic, but which the page takes as it takes any sample.
      engine.statsSaid(statsSample());
    });
    const table = await screen.findByRole("table", { name: "The engine at this moment" });
    expect(within(table).getByRole("row", { name: /Processor, of one/ })).toHaveTextContent(
      "not over a second yet",
    );
    expect(within(table).getByRole("row", { name: /Read by the process/ })).toHaveTextContent(
      "not over a second yet",
    );
    expect(screen.getByLabelText("Processor over the last samples, newest last")).toHaveTextContent(
      "No history yet.",
    );
  });
});
