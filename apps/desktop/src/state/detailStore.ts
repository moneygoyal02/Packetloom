import type { Answer, DownloadDetail, ProgressData, UpdateParams } from "@dlm/protocol";
import { createStore } from "zustand/vanilla";
import type { EngineConnection } from "../bridge/engine";
import { strings } from "../strings";
import { Reader } from "./reader";

interface Panel {
  id: number | null;
  detail: DownloadDetail | null;
  failure: string | null;
  busy: boolean;
  notice: string | null;
  problem: string | null;
}
const initial: Panel = {
  id: null,
  detail: null,
  failure: null,
  busy: false,
  notice: null,
  problem: null,
};
export type Change =
  { answer: Answer } | { url: string } | { update: Omit<UpdateParams, "id"> } | { compute: true };

/** One open record. Neither the selection nor the position of a row identifies it. */
export class DetailStore {
  readonly state = createStore<Panel>(() => initial);
  private readonly reader: Reader;
  private readonly engine: EngineConnection;
  private revision = 0;
  private opened = 0;
  private lastRead = 0;
  constructor(engine: EngineConnection, visible: () => boolean) {
    this.engine = engine;
    this.reader = new Reader({
      visible: () => visible() && this.state.getState().id !== null,
      read: () => this.read(),
    });
  }
  open(id: number | null): void {
    this.opened++;
    this.revision++;
    this.reader.hidden();
    this.state.setState({ ...initial, id });
    if (id !== null) this.reader.atOnce();
  }
  hidden(): void {
    this.revision++;
    this.reader.hidden();
  }
  refresh(): void {
    if (this.state.getState().id === null) return;
    this.revision++;
    this.reader.atOnce();
  }
  changed(id: number): void {
    if (this.state.getState().id === id) this.reader.stale();
  }
  removed(id: number): void {
    if (this.state.getState().id !== id) return;
    this.revision++;
    this.opened++;
    this.state.setState({ ...initial, id, failure: strings.detail.removed });
  }
  progress(data: ProgressData): void {
    const { id } = this.state.getState();
    if (id !== null && Date.now() - this.lastRead >= 10000 && data.rows.some(([key]) => key === id))
      this.reader.stale();
  }
  private async read(): Promise<void> {
    const { id } = this.state.getState();
    if (id === null) return;
    const revision = this.revision;
    this.lastRead = Date.now();
    try {
      const detail = await this.engine.call("downloads.get", { id, history: 50 });
      if (revision === this.revision) this.state.setState({ detail, failure: null });
    } catch (error) {
      if (revision === this.revision)
        this.state.setState({ detail: null, failure: failure(error) });
    }
  }
  /** Never retain submitted credentials or base an edit on a newly selected download. */
  async change(record: DownloadDetail, change: Change): Promise<void> {
    const { detail, busy } = this.state.getState();
    if (busy || record !== detail) return;
    const { id } = record.download;
    const opened = this.opened;
    this.state.setState({ busy: true, notice: null, problem: null });
    try {
      let notice: string = strings.detail.accepted;
      if ("answer" in change)
        await this.engine.call("downloads.resolve", { id, answer: change.answer });
      else if ("url" in change)
        await this.engine.call("downloads.refresh_url", { id, url: change.url });
      else if ("update" in change)
        await this.engine.call("downloads.update", { ...change.update, id });
      else
        notice = strings.detail.currentHash(
          (await this.engine.call("downloads.compute_digest", { id })).digest,
        );
      if (opened === this.opened) this.state.setState({ notice });
    } catch (error) {
      if (opened === this.opened) this.state.setState({ problem: failure(error) });
    } finally {
      if (opened === this.opened) {
        this.state.setState({ busy: false });
        this.refresh();
      }
    }
  }
}
function failure(error: unknown): string {
  return error instanceof Error ? error.message : strings.detail.unavailable;
}
