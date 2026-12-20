import { describe, expect, it, vi } from "vitest";

import { EngineConnection } from "../bridge/engine";
import { FakeEngine } from "../test/fakeEngine";
import { createAppStore } from "./appStore";

function setup() {
  const engine = new FakeEngine();
  const store = createAppStore(new EngineConnection(engine, { name: "test", version: "1" }));
  return { engine, store };
}

describe("app store", () => {
  it("starts as connecting, with no settings invented before the engine answers", () => {
    const { store } = setup();

    expect(store.getState().engine).toEqual({ phase: "connecting" });
    expect(store.getState().settings).toBeNull();
  });

  it("loads the engine's information and settings on start", async () => {
    const { engine, store } = setup();
    engine.settings = { general: { theme: "dark", close_button: "quit" } };

    await store.getState().start();

    const state = store.getState();
    expect(state.engine).toMatchObject({ phase: "connected", info: { schema_version: 1 } });
    expect(state.settings).toEqual({ general: { theme: "dark", close_button: "quit" } });
  });

  it("starts only once even when asked twice", async () => {
    const { engine, store } = setup();

    await Promise.all([store.getState().start(), store.getState().start()]);

    expect(engine.count("engine.hello")).toBe(1);
    expect(engine.count("settings.get")).toBe(1);
  });

  it("reports the engine as unavailable when it cannot be reached, and can try again", async () => {
    const { engine, store } = setup();
    engine.unreachable = true;

    await store.getState().start();
    expect(store.getState().engine).toEqual({
      phase: "unavailable",
      message: "the shell did not answer",
    });
    expect(store.getState().settings).toBeNull();

    engine.unreachable = false;
    await store.getState().start();
    expect(store.getState().engine.phase).toBe("connected");
  });

  it("says what an engine of another protocol version means, in the page's own words", async () => {
    const { engine, store } = setup();
    engine.failNext(
      "engine.hello",
      "protocol_unsupported",
      "no protocol version is supported by both sides",
    );

    await store.getState().start();

    expect(store.getState().engine).toEqual({
      phase: "unavailable",
      message:
        "An engine of another version is running and cannot serve this program. It is left to finish its work; this program starts its own engine once that one has ended.",
    });
    // The engine's own words for every other refusal.
    engine.failNext("engine.hello", "internal", "internal error (reference 000002)");
    await store.getState().start();
    expect(store.getState().engine).toEqual({
      phase: "unavailable",
      message: "internal error (reference 000002)",
    });
  });

  it("shows a changed setting only after the engine has confirmed it", async () => {
    const { engine, store } = setup();
    await store.getState().start();

    await store.getState().updateSettings({ general: { theme: "light" } });

    expect(engine.requests.at(-1)).toEqual({
      method: "settings.set",
      params: { general: { theme: "light" } },
    });
    expect(store.getState().settings?.general).toEqual({ theme: "light", close_button: "tray" });
    expect(store.getState().settingsError).toBeNull();
  });

  it("keeps what the engine says of its own settings when a setting of the window changes", async () => {
    const { store } = setup();
    await store.getState().start();
    expect(store.getState().settings?.engine?.mode).toBe("balanced");

    await store.getState().updateSettings({ general: { close_button: "quit" } });

    expect(store.getState().settings?.general.close_button).toBe("quit");
    expect(store.getState().settings?.engine).toEqual({
      mode: "balanced",
      proxy: { kind: "system" },
      changed_source: "start_over",
      history: { days: 30, entries: 10000 },
      snapshots: true,
      background: false,
    });
  });

  it("keeps the previous settings and records the reason when a change is refused", async () => {
    const { engine, store } = setup();
    await store.getState().start();
    engine.failNext("settings.set", "internal", "internal error (reference 000001)");

    await store.getState().updateSettings({ general: { theme: "dark" } });

    expect(store.getState().settings?.general.theme).toBe("system");
    expect(store.getState().settingsError).toBe("internal error (reference 000001)");
  });

  it("follows settings changed elsewhere", async () => {
    const { engine, store } = setup();
    await store.getState().start();

    engine.announceSettings({ general: { theme: "dark", close_button: "quit" } });

    expect(store.getState().settings).toEqual({ general: { theme: "dark", close_button: "quit" } });
  });

  it("reads the settings again when the engine says that events were lost: a change may have been among them", async () => {
    const { engine, store } = setup();
    await store.getState().start();
    const asked = engine.count("settings.get");
    // A setting changed, and the event that said so was dropped.
    engine.settings = { general: { theme: "dark", close_button: "quit" } };

    engine.announceLost(12);
    await vi.waitFor(() => {
      expect(store.getState().settings?.general.theme).toBe("dark");
    });

    expect(engine.count("settings.get")).toBe(asked + 1);
  });

  it("keeps the settings it has when they cannot be read again", async () => {
    const { engine, store } = setup();
    await store.getState().start();
    engine.failNext("settings.get", "internal", "internal error (reference 000005)");

    engine.announceLost(1);
    await vi.waitFor(() => {
      expect(engine.count("settings.get")).toBe(2);
    });

    expect(store.getState().settings?.general.theme).toBe("system");
    expect(store.getState().settingsError).toBeNull();
  });

  it("changes a setting for whoever says for itself why that was refused: with the engine's reason, and without a word in the settings", async () => {
    const { engine, store } = setup();
    await store.getState().start();

    await store.getState().changeSettings({ engine: { download_folder: "D:/Downloads" } });
    expect(store.getState().settings?.engine?.download_folder).toBe("D:/Downloads");
    expect(engine.settings.engine?.download_folder).toBe("D:/Downloads");

    engine.foldersNotThere.add("E:/Gone");
    const refused = store.getState().changeSettings({ engine: { download_folder: "E:/Gone" } });
    await expect(refused).rejects.toMatchObject({
      code: "path_invalid",
      message: "engine.download_folder: the destination folder does not exist",
    });
    // The settings are as they were, and the settings dialog has nothing to say of it.
    expect(store.getState().settings?.engine?.download_folder).toBe("D:/Downloads");
    expect(store.getState().settingsError).toBeNull();
  });

  it("leaves nothing behind that listens when a start fails half way", async () => {
    const { engine, store } = setup();
    engine.failNext("events.subscribe", "internal", "internal error (reference 000006)");

    await store.getState().start();
    expect(store.getState().engine.phase).toBe("unavailable");
    await store.getState().start();
    expect(store.getState().engine.phase).toBe("connected");

    const changes: unknown[] = [];
    store.subscribe((state) => changes.push(state.settings));
    engine.announceSettings({ general: { theme: "dark", close_button: "quit" } });
    // One listener took the change: a second one from the start that failed would take it again.
    expect(changes).toHaveLength(1);
  });
});
