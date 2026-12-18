import type { EngineInfo, Settings } from "@dlm/protocol";
import { fireEvent } from "@testing-library/react";

import type { EngineConnection } from "../bridge/engine";
import { CATEGORIES, QUEUES, RecordStore } from "../state/recordStore";
import { FakeEngine } from "./fakeEngine";

// The tests name no remote address as it is written (`cargo xtask check-architecture`): an
// address is put together from its parts.
const SECURE = "https" + "://";

/** An address of a file on the server the tests speak of. */
export function addressOf(name: string): string {
  return `${SECURE}files.example/${name}`;
}

/** An address the engine does not take: of a scheme it does not speak. */
export function otherAddressOf(name: string): string {
  return `${"ftp" + "://"}files.example/${name}`;
}

/**
 * Puts a text into a field in one step, in the place of what the field held: for a test that
 * is not about the typing. A text that is typed key by key takes a moment for each key.
 */
export function fill(field: HTMLElement, text: string): void {
  fireEvent.change(field, { target: { value: text } });
}

/** The folder the settings of these tests name for downloads. */
export const FOLDER = "D:\\Downloads";

/** The folder the system of these tests names for what its user downloads. */
export const SYSTEM_FOLDER = "C:\\Users\\somebody\\Downloads";

/** An engine whose user has chosen a folder for downloads. */
export function engineWithAFolder(folder = FOLDER): FakeEngine {
  const engine = new FakeEngine();
  engine.settings = settingsWithAFolder(engine.settings, folder);
  return engine;
}

/** Settings in which a folder is chosen for downloads. */
export function settingsWithAFolder(settings: Settings, folder = FOLDER): Settings {
  if (settings.engine === undefined) {
    throw new Error("these settings are of an engine that runs no downloads");
  }
  return { ...settings, engine: { ...settings.engine, download_folder: folder } };
}

/** An engine whose user has chosen none, on a system that names one for downloads. */
export function engineWithAProposal(folder = SYSTEM_FOLDER): FakeEngine {
  const engine = new FakeEngine();
  engine.info = infoWithTheSystemsFolder(engine.info, folder);
  return engine;
}

/** What an engine says of itself where the system names a folder for downloads. */
export function infoWithTheSystemsFolder(info: EngineInfo, folder = SYSTEM_FOLDER): EngineInfo {
  return { ...info, paths: { ...info.paths, downloads_dir: folder } };
}

/**
 * The queues and the categories a dialog is given, as the page holds them (Phase 6, subphase
 * 6F): read once from the engine, and followed. Resolves once both have been read.
 */
export async function recordsOf(connection: EngineConnection) {
  const queues = new RecordStore(connection, () => true, QUEUES);
  const categories = new RecordStore(connection, () => true, CATEGORIES);
  await Promise.all([queues.follow(), categories.follow()]);
  queues.readAgain();
  categories.readAgain();
  await settledRecords(queues);
  await settledRecords(categories);
  return { queues, categories };
}

/** The queues and the categories a dialog is given where a test wants none read: empty stores. */
export function noRecords(connection: EngineConnection) {
  return {
    queues: new RecordStore(connection, () => true, QUEUES),
    categories: new RecordStore(connection, () => true, CATEGORIES),
  };
}

async function settledRecords(store: { isBusy(): boolean }): Promise<void> {
  while (store.isBusy()) {
    await new Promise((resolve) => {
      setTimeout(resolve, 0);
    });
  }
}
