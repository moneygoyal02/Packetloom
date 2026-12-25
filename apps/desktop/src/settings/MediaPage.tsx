import type {
  JsRuntimeChoice,
  MediaJob,
  MediaJobsResult,
  MediaSettings,
  PlaylistPolicy,
  SettingsPatch,
  Tool,
  ToolCheck,
  ToolProgress,
  ToolState,
  ToolsResult,
} from "@dlm/protocol";
import { useEffect, useId, useState } from "react";

import type { EngineConnection } from "../bridge/engine";
import { formatBytes, formatPercent } from "../state/format";
import { strings } from "../strings";
import { button, field } from "./pages";

const words = strings.settings.media;

/** The four tools, in the order the page shows them. */
const TOOLS: readonly Tool[] = ["yt_dlp", "js_runtime", "ffmpeg", "ffprobe"];
const RUNTIMES: readonly JsRuntimeChoice[] = ["auto", "deno", "node", "quickjs"];
const POLICIES: readonly PlaylistPolicy[] = ["best_file", "audio_only"];

/** The name of a tool as the page says it. */
export function toolName(tool: Tool): string {
  return words.names[tool];
}

export interface MediaPageProps {
  connection: EngineConnection;
  /** The settings of the media manager as the engine confirmed them; left out by an engine without it. */
  media: MediaSettings | undefined;
  /** Whether the engine lists the capability `tools`. */
  served: boolean;
  /** Whether the proxy of the settings has a sign-in, which is never given to a tool (Decision M). */
  proxySignedIn: boolean;
  /** A choice was made: a button, a list. Sent at once. */
  onChange(patch: SettingsPatch): void;
}

/**
 * The Media page (Phase 8, subphase 8C; docs/phase-8-plan.md, sections 2.13 and 4.4): the
 * acknowledgement of what the media features are for, the JavaScript runtime and the policy
 * of the playlists, the note on a proxy with a sign-in, and the four tools as the engine finds
 * them, each with its buttons. A tool is fetched by the engine, from its project's own release
 * page, on the click here and never by itself; the page asks and shows what the engine
 * answered, and follows what it says of a fetch meanwhile.
 */
export function MediaPage({ connection, media, served, proxySignedIn, onChange }: MediaPageProps) {
  if (!served || media === undefined) {
    return (
      <section aria-label={strings.settings.pageNames.media}>
        <p className="text-content-muted">{words.notServed}</p>
      </section>
    );
  }
  return (
    <section aria-label={strings.settings.pageNames.media} className="flex flex-col gap-5">
      <Acknowledgement media={media} onChange={onChange} />
      <Choices media={media} onChange={onChange} />
      {proxySignedIn && (
        <p role="note" className="text-xs text-content-muted">
          {words.proxyNote}
        </p>
      )}
      <Tools connection={connection} />
      <JobsSection connection={connection} />
    </section>
  );
}

/** What the list of the jobs has come to. */
type JobsReading =
  | { readonly phase: "reading" }
  | { readonly phase: "failed"; readonly failure: string }
  | { readonly phase: "ready"; readonly jobs: readonly MediaJob[] };

/** How many of the jobs that ended are shown. */
const ENDED_SHOWN = 10;

/**
 * The jobs of FFmpeg (Phase 9, subphase 9C; docs/phase-9-plan.md, section 4.7): the queued
 * and the running ones, each with a cancel, and the last that ended, as the engine lists them
 * and as the events say they go.
 */
function JobsSection({ connection }: { connection: EngineConnection }) {
  const words = strings.settings.media.jobs;
  const [reading, setReading] = useState<JobsReading>({ phase: "reading" });
  const [said, setSaid] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const headingId = useId();
  useEffect(() => {
    let live = true;
    const read = () => {
      connection.call("media.jobs.list").then(
        (result: MediaJobsResult) => {
          if (live) {
            setReading({ phase: "ready", jobs: result.jobs });
          }
        },
        (error: unknown) => {
          if (live) {
            setReading({ phase: "failed", failure: messageOf(error) });
          }
        },
      );
    };
    read();
    let end: (() => void) | null = null;
    void connection
      .on("media.job.updated", (job: MediaJob) => {
        setReading((before) => {
          if (before.phase !== "ready") {
            return before;
          }
          const others = before.jobs.filter((candidate) => candidate.id !== job.id);
          const atWork = others.filter(
            (candidate) => candidate.state === "queued" || candidate.state === "running",
          );
          const ended = others.filter(
            (candidate) => candidate.state !== "queued" && candidate.state !== "running",
          );
          const isAtWork = job.state === "queued" || job.state === "running";
          return {
            phase: "ready",
            jobs: isAtWork ? [...atWork, job, ...ended] : [...atWork, job, ...ended],
          };
        });
      })
      .then((ends) => {
        if (live) {
          end = ends;
        } else {
          ends();
        }
      });
    return () => {
      live = false;
      end?.();
    };
  }, [connection]);
  const cancel = (job: MediaJob) => {
    setProblem(null);
    connection.call("media.job.cancel", { id: job.id }).then(
      () => setSaid(words.cancelled(String(job.id))),
      (error: unknown) => setProblem(words.cancelFailed(messageOf(error))),
    );
  };
  const atWork =
    reading.phase === "ready"
      ? reading.jobs.filter((job) => job.state === "queued" || job.state === "running")
      : [];
  const ended =
    reading.phase === "ready"
      ? reading.jobs
          .filter((job) => job.state !== "queued" && job.state !== "running")
          .slice(0, ENDED_SHOWN)
      : [];
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-3">
      <h3 id={headingId} className="font-semibold">
        {words.heading}
      </h3>
      <p className="text-xs text-content-muted">{words.intro}</p>
      {reading.phase === "reading" && <p className="text-content-muted">{words.reading}</p>}
      {reading.phase === "failed" && (
        <p role="alert" className="text-danger">
          {words.notRead(reading.failure)}
        </p>
      )}
      {reading.phase === "ready" && atWork.length === 0 && ended.length === 0 && (
        <p className="text-content-muted">{words.none}</p>
      )}
      {atWork.length > 0 && (
        <div>
          <h4 className="text-sm font-semibold">{words.atWork}</h4>
          <ul className="divide-y divide-line text-sm">
            {atWork.map((job) => (
              <li key={job.id} className="flex items-center gap-3 py-1">
                <span className="flex-1">
                  {words.line(
                    strings.detail.media.jobKinds[job.kind],
                    strings.detail.media.jobStates[job.state],
                    job.download === undefined ? "–" : String(job.download),
                  )}
                  {job.percent !== undefined && ` · ${words.percent(formatPercent(job.percent))}`}
                </span>
                <button type="button" className={button} onClick={() => cancel(job)}>
                  {words.cancel}
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}
      {ended.length > 0 && (
        <div>
          <h4 className="text-sm font-semibold">{words.ended}</h4>
          <ul className="divide-y divide-line text-sm">
            {ended.map((job) => (
              <li key={job.id} className="py-1">
                {words.line(
                  strings.detail.media.jobKinds[job.kind],
                  strings.detail.media.jobStates[job.state],
                  job.download === undefined ? "–" : String(job.download),
                )}
                {job.output !== undefined && ` ${words.output(job.output)}`}
                {job.error !== undefined && (
                  <span className="text-danger"> {words.error(job.error.message)}</span>
                )}
              </li>
            ))}
          </ul>
        </div>
      )}
      <p aria-live="polite" className="text-content-muted">
        {said}
      </p>
      {problem !== null && (
        <p role="alert" className="text-danger">
          {problem}
        </p>
      )}
    </section>
  );
}

/** The words the user acknowledges once, with the button, and the date once they have. Shown
 * on the Media page, and in the Media dialog until they are acknowledged (subphase 8D). */
export function Acknowledgement({
  media,
  onChange,
}: {
  media: MediaSettings;
  onChange(patch: SettingsPatch): void;
}) {
  const headingId = useId();
  const acknowledged = media.acknowledged;
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-2">
      <h3 id={headingId} className="font-semibold">
        {words.acknowledgementHeading}
      </h3>
      <p className="text-xs">{words.acknowledgement}</p>
      {acknowledged === undefined ? (
        <div>
          <button
            type="button"
            className={button}
            onClick={() => {
              onChange({ media: { acknowledged: true } });
            }}
          >
            {words.understand}
          </button>
        </div>
      ) : (
        <p className="text-xs text-content-muted">
          {words.acknowledgedOn(new Date(acknowledged).toLocaleDateString())}
        </p>
      )}
    </section>
  );
}

/** The runtime and the policy of the playlists: each a list, sent at once. */
function Choices({
  media,
  onChange,
}: {
  media: MediaSettings;
  onChange(patch: SettingsPatch): void;
}) {
  const runtimeId = useId();
  const policyId = useId();
  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-center gap-2">
        <label htmlFor={runtimeId}>{words.runtime}</label>
        <select
          id={runtimeId}
          className="rounded border border-line bg-surface px-2 py-1"
          value={media.js_runtime}
          onChange={(event) => {
            const chosen = RUNTIMES.find((runtime) => runtime === event.target.value) ?? "auto";
            onChange({ media: { js_runtime: chosen } });
          }}
        >
          {RUNTIMES.map((runtime) => (
            <option key={runtime} value={runtime}>
              {words.runtimes[runtime]}
            </option>
          ))}
        </select>
      </div>
      <p className="text-xs text-content-muted">{words.runtimeNote}</p>
      <div className="flex items-center gap-2">
        <label htmlFor={policyId}>{words.playlistPolicy}</label>
        <select
          id={policyId}
          className="rounded border border-line bg-surface px-2 py-1"
          value={media.playlist_policy}
          onChange={(event) => {
            const chosen = POLICIES.find((policy) => policy === event.target.value) ?? "best_file";
            onChange({ media: { playlist_policy: chosen } });
          }}
        >
          {POLICIES.map((policy) => (
            <option key={policy} value={policy}>
              {words.policies[policy]}
            </option>
          ))}
        </select>
      </div>
    </div>
  );
}

type Reading =
  | { readonly phase: "reading" }
  | { readonly phase: "ready"; readonly result: ToolsResult }
  | { readonly phase: "failed"; readonly failure: string };

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** `record` without the entry of `tool`. */
function without(
  record: Partial<Record<Tool, Fetching>>,
  tool: Tool,
): Partial<Record<Tool, Fetching>> {
  const next: Partial<Record<Tool, Fetching>> = {};
  for (const other of TOOLS) {
    const entry = record[other];
    if (other !== tool && entry !== undefined) {
      next[other] = entry;
    }
  }
  return next;
}

/** How far a fetch has come, as the engine last said it. */
interface Fetching {
  readonly version: string;
  readonly bytes: number;
  readonly total: number | undefined;
}

/**
 * The four tools as the engine finds them, read when the page is shown and followed while it
 * is: a fetch on another page, or in the command-line client, is seen here too.
 */
function Tools({ connection }: { connection: EngineConnection }) {
  const [reading, setReading] = useState<Reading>({ phase: "reading" });
  const [busy, setBusy] = useState<Tool | null>(null);
  const [fetching, setFetching] = useState<Partial<Record<Tool, Fetching>>>({});
  const [said, setSaid] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const headingId = useId();

  useEffect(() => {
    let live = true;
    connection.call("tools.list").then(
      (result) => {
        if (live) setReading({ phase: "ready", result });
      },
      (error: unknown) => {
        if (live) setReading({ phase: "failed", failure: messageOf(error) });
      },
    );
    const removals: (() => void)[] = [];
    const listen = async () => {
      const changed = await connection.on("tools.changed", (result: ToolsResult) => {
        setReading({ phase: "ready", result });
      });
      const progress = await connection.on("tools.progress", (data: ToolProgress) => {
        setFetching((before) => ({
          ...before,
          [data.tool]: { version: data.version, bytes: data.bytes, total: data.total },
        }));
      });
      if (live) {
        removals.push(changed, progress);
      } else {
        changed();
        progress();
      }
    };
    listen().catch(() => undefined);
    return () => {
      live = false;
      for (const remove of removals) {
        remove();
      }
    };
  }, [connection]);

  /** One request of a tool, with what is said meanwhile and after. */
  const act = (tool: Tool, during: string, after: string, asked: Promise<ToolsResult>) => {
    setBusy(tool);
    setProblem(null);
    setSaid(during);
    const done = () => {
      setBusy(null);
      setFetching((before) => without(before, tool));
    };
    asked.then(
      (result) => {
        setReading({ phase: "ready", result });
        done();
        setSaid(after);
      },
      (error: unknown) => {
        done();
        setSaid("");
        setProblem(words.refused(toolName(tool), messageOf(error)));
      },
    );
  };

  const install = (tool: Tool, version?: string) => {
    const label = toolName(tool);
    act(
      tool,
      words.fetching(label),
      words.fetched(label),
      connection.call("tools.install", version === undefined ? { tool } : { tool, version }),
    );
  };
  const remove = (tool: Tool, version: string) => {
    const label = toolName(tool);
    act(
      tool,
      words.removing(label),
      words.removed(label),
      connection.call("tools.remove", { tool, version }),
    );
  };
  const nameOwn = (tool: Tool, path: string | null) => {
    const label = toolName(tool);
    act(
      tool,
      path === null ? words.forgetting(label) : words.judging(label),
      path === null ? words.forgotten(label) : words.nowOwn(label),
      connection.call("tools.use_own", path === null ? { tool } : { tool, path }),
    );
  };

  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-3">
      <h3 id={headingId} className="font-semibold">
        {words.toolsHeading}
      </h3>
      <p className="text-xs text-content-muted">{words.toolsIntro}</p>
      {reading.phase === "reading" && <p className="text-content-muted">{words.reading}</p>}
      {reading.phase === "failed" && (
        <p role="alert" className="text-danger">
          {words.notRead(reading.failure)}
        </p>
      )}
      {reading.phase === "ready" && (
        <>
          {TOOLS.map((tool) => {
            const state = reading.result.tools.find((candidate) => candidate.tool === tool);
            return state === undefined ? null : (
              <ToolRow
                key={tool}
                state={state}
                busy={busy}
                fetching={fetching[tool]}
                connection={connection}
                install={install}
                remove={remove}
                nameOwn={nameOwn}
              />
            );
          })}
          <p className="text-xs text-content-muted">
            {words.folder(reading.result.folder, formatBytes(reading.result.folder_bytes))}
          </p>
        </>
      )}
      <p role="status" className="text-content-muted">
        {said}
      </p>
      {problem !== null && (
        <p role="alert" className="text-danger">
          {problem}
        </p>
      )}
    </section>
  );
}

/** What is said of a tool that was found, or not. */
export function standingOf(state: ToolState): string {
  if (!state.found) {
    return words.notFound;
  }
  const version = state.version ?? "";
  const source = state.source === undefined ? "" : words.sources[state.source];
  const runtime = state.runtime === undefined ? "" : words.runtimeNames[state.runtime];
  const line = words.found(version, [runtime, source].filter((part) => part !== "").join(", "));
  return state.too_old ? `${line} ${words.tooOld}` : line;
}

function ToolRow({
  state,
  busy,
  fetching,
  connection,
  install,
  remove,
  nameOwn,
}: {
  state: ToolState;
  busy: Tool | null;
  fetching: Fetching | undefined;
  connection: EngineConnection;
  install(tool: Tool, version?: string): void;
  remove(tool: Tool, version: string): void;
  nameOwn(tool: Tool, path: string | null): void;
}) {
  const { tool } = state;
  const label = toolName(tool);
  const [ownPath, setOwnPath] = useState("");
  const [checked, setChecked] = useState<ToolCheck | null>(null);
  const [checking, setChecking] = useState(false);
  const [checkFailed, setCheckFailed] = useState<string | null>(null);
  const pathId = useId();
  const disabled = busy !== null;
  const fetchedAtPin = state.source === "fetched" && state.version === state.pin.version;

  return (
    <fieldset className="flex flex-col gap-2 rounded border border-line p-3" disabled={disabled}>
      <legend className="px-1 font-semibold">{label}</legend>
      <p className="text-sm">{standingOf(state)}</p>
      {state.path !== undefined && (
        <p className="text-xs text-content-muted break-all">{words.at(state.path)}</p>
      )}
      <p className="text-xs text-content-muted">
        {state.pin.fetchable
          ? words.pinned(state.pin.version, formatBytes(state.pin.size))
          : words.pinnedLater(state.pin.version)}
        {(tool === "ffmpeg" || tool === "ffprobe") &&
          ` ${words.sharedFolder(toolName(tool === "ffmpeg" ? "ffprobe" : "ffmpeg"))}`}
      </p>
      {fetching !== undefined && (
        <p role="status" className="text-xs">
          {words.progress(
            fetching.version,
            formatBytes(fetching.bytes),
            fetching.total === undefined ? null : formatBytes(fetching.total),
          )}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-2">
        {state.pin.fetchable && !fetchedAtPin && (
          <button
            type="button"
            className={button}
            onClick={() => {
              install(tool);
            }}
          >
            {words.install(state.pin.version)}
          </button>
        )}
        {state.source === "fetched" && state.version !== undefined && (
          <button
            type="button"
            className={button}
            onClick={() => {
              remove(tool, state.version ?? "");
            }}
          >
            {words.remove(state.version)}
          </button>
        )}
        {state.pin.fetchable && (
          <button
            type="button"
            className={button}
            disabled={checking}
            onClick={() => {
              setChecking(true);
              setCheckFailed(null);
              connection.call("tools.check", { tool }).then(
                (result) => {
                  setChecked(result);
                  setChecking(false);
                },
                (error: unknown) => {
                  setCheckFailed(messageOf(error));
                  setChecking(false);
                },
              );
            }}
          >
            {words.check}
          </button>
        )}
      </div>
      {checked !== null && (
        <div className="flex flex-wrap items-center gap-2 text-sm">
          <span>
            {checked.newer ? words.newer(checked.latest) : words.latestAlready(checked.latest)}
          </span>
          {checked.newer && (
            <button
              type="button"
              className={button}
              onClick={() => {
                install(tool, checked.latest);
              }}
            >
              {words.install(checked.latest)}
            </button>
          )}
        </div>
      )}
      {checkFailed !== null && (
        <p role="alert" className="text-sm text-danger">
          {words.checkFailed(checkFailed)}
        </p>
      )}
      <div className="flex flex-wrap items-end gap-2">
        <div className="min-w-0 flex-1">
          <label htmlFor={pathId} className="block text-xs">
            {words.ownPath(label)}
          </label>
          <input
            id={pathId}
            className={field}
            value={ownPath}
            spellCheck={false}
            placeholder={words.ownPathHint}
            onChange={(event) => {
              setOwnPath(event.target.value);
            }}
          />
        </div>
        <button
          type="button"
          className={button}
          disabled={ownPath.trim() === ""}
          onClick={() => {
            nameOwn(tool, ownPath.trim());
          }}
        >
          {words.useOwn}
        </button>
        {state.source === "own" && (
          <button
            type="button"
            className={button}
            onClick={() => {
              nameOwn(tool, null);
            }}
          >
            {words.forgetOwn}
          </button>
        )}
      </div>
    </fieldset>
  );
}
