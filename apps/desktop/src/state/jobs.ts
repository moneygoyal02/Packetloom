import type {
  MediaConvertParams,
  MediaJob,
  MediaJobBrief,
  MediaJobsResult,
  MediaOperations,
} from "@dlm/protocol";

import type { EngineConnection } from "../bridge/engine";
import { formatPercent } from "./format";
import { strings } from "../strings";

// The jobs of the media manager as the page asks for them and reads them (Phase 9, subphase
// 9C; docs/phase-9-plan.md, sections 4.2, 4.6 and 4.7): what a completed download's file
// allows, the job queued for it, the list of the jobs with a cancel each, and the event that
// says how a job goes. No component is needed for any of it.

/** The words of the engine for the jobs, through one connection. */
export class Jobs {
  constructor(private readonly connection: EngineConnection) {}

  /** What the copy of FFmpeg in use can do with the file of download `id`. */
  operations(id: number): Promise<MediaOperations> {
    return this.connection.call("media.operations", { download: id });
  }

  /** Queues one operation; the job as queued. */
  convert(params: MediaConvertParams): Promise<MediaJob> {
    return this.connection.call("media.convert", params);
  }

  /** Cancels a job; the job as it stands after. */
  cancel(id: number): Promise<MediaJob> {
    return this.connection.call("media.job.cancel", { id });
  }

  /** Every job queued or running, then the last that ended. */
  list(): Promise<MediaJobsResult> {
    return this.connection.call("media.jobs.list");
  }

  /** Listens for every change of a job; resolves with what ends the listening. */
  follow(listener: (job: MediaJob) => void): Promise<() => void> {
    return this.connection.on("media.job.updated", listener);
  }
}

/**
 * What the cell of the state says of a download's job (section 4.7): the job while it is
 * queued or running, with its percentage where it has one; "Job failed" where the latest
 * failed; nothing otherwise, so that the state of the download shows.
 */
export function jobText(job: MediaJobBrief | undefined): string | null {
  if (job === undefined || job.kind === "thumbnail") {
    return null;
  }
  const words = strings.list.jobs;
  switch (job.state) {
    case "queued":
      return words.queued[job.kind];
    case "running": {
      const what = words.running[job.kind];
      return job.percent === undefined ? what : words.withPercent(what, formatPercent(job.percent));
    }
    case "failed":
      return words.failed;
    case "completed":
    case "cancelled":
      return null;
  }
}

/** The job of a download as the details say it: its kind, its state and its number. */
export function jobLine(job: MediaJobBrief): string {
  const words = strings.detail.media;
  const state =
    job.state === "running" && job.percent !== undefined
      ? `${words.jobStates.running} ${formatPercent(job.percent)}`
      : words.jobStates[job.state];
  return words.jobOf(words.jobKinds[job.kind], state, String(job.id));
}
