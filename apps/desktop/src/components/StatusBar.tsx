import type { ResourceMode } from "@dlm/protocol";
import { useState } from "react";

import type { EngineStatus } from "../state/appStore";
import type { CountsStore } from "../state/countsStore";
import { formatRate } from "../state/format";
import type { ProgressStore } from "../state/progressStore";
import { strings } from "../strings";
import { DownloadsSummary } from "./DownloadsSummary";

/** The limit on bytes a second that is in force, and who holds it (Phase 6, subphase 6F). */
export interface LimitInForce {
  readonly rate: number;
  /** The name of the schedule that holds it in the place of the settings; `null` for the user's own. */
  readonly heldBy: string | null;
}

/** What the button beside the limit asks for. */
export type LimitRequest =
  /** The user's limit is taken out of the settings; its value is remembered. */
  | { readonly kind: "off"; readonly rate: number }
  /** The limit that was last turned on is put back into the settings. */
  | { readonly kind: "on"; readonly rate: number }
  /** No limit was ever turned on: the page of the settings that sets one is asked for. */
  | { readonly kind: "set" };

export interface StatusBarProps {
  engine: EngineStatus;
  /** The mode the engine is in, where it has said so. */
  mode: ResourceMode | undefined;
  counts: CountsStore;
  progress: ProgressStore;
  /** The limit in force, where one is. Left out by a page of an engine without limits. */
  limit?: LimitInForce | null | undefined;
  /** The last limit the user turned on, bytes a second, where the interface remembers one. */
  limitLast?: number | undefined;
  /** The button beside the limit was pressed. Rejects with the engine's reason. */
  onLimit?(request: LimitRequest): Promise<void>;
}

/**
 * The name the status bar has in the document. The rate of a download stands in its row as
 * well, so a script that reads the page asks for what stands in here, and not for a text
 * wherever it stands.
 */
export const STATUS_BAR_ID = "status-bar";

/** The name the button of the limit has in the document. */
export const LIMIT_BUTTON_ID = "status-limit";

/**
 * The line at the foot of the window: how many downloads are at work and how many wait, their
 * rate, the limit in force with the button that turns the user's own on and off, the mode the
 * engine is in, and whether the engine is there.
 *
 * Only the state of the engine is announced to a screen reader. The counts and the rate change
 * many times a minute, and are read by whoever goes to them (docs/architecture.md, section 8.4).
 *
 * **The limit** (docs/phase-6-plan.md, section 4.8): where the user's own is in force the
 * button turns it off and remembers it; where none is, the button turns the last one on again;
 * and where none was ever turned on, it opens the page of the settings that sets one. A limit a
 * schedule holds in the place of the settings is said with the schedule's name, and the button
 * stands aside while the window lasts.
 */
export function StatusBar({
  engine,
  mode,
  counts,
  progress,
  limit,
  limitLast,
  onLimit,
}: StatusBarProps) {
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const request: LimitRequest | null =
    limit === undefined || limit === null
      ? limitLast === undefined
        ? { kind: "set" }
        : { kind: "on", rate: limitLast }
      : limit.heldBy === null
        ? { kind: "off", rate: limit.rate }
        : null;
  const buttonText =
    request === null
      ? null
      : request.kind === "off"
        ? strings.status.turnLimitOff
        : request.kind === "on"
          ? strings.status.turnLimitOn(formatRate(request.rate))
          : strings.status.setALimit;

  return (
    <footer
      id={STATUS_BAR_ID}
      className="flex items-center gap-3 border-t border-line px-3 py-1 text-xs text-content-muted"
    >
      <DownloadsSummary counts={counts} progress={progress} />
      {limit !== undefined && (
        <span
          className="flex items-center gap-1"
          title={limit !== null && limit.heldBy !== null ? strings.status.limitHeld : undefined}
        >
          <span>
            {limit === null
              ? strings.status.limitOff
              : limit.heldBy === null
                ? strings.status.limit(formatRate(limit.rate))
                : strings.status.limitHeldBy(formatRate(limit.rate), limit.heldBy)}
          </span>
          {request !== null && onLimit !== undefined && buttonText !== null && (
            <button
              type="button"
              id={LIMIT_BUTTON_ID}
              className="rounded border border-line px-1.5 py-0 text-content aria-disabled:opacity-60"
              aria-disabled={busy ? true : undefined}
              onClick={() => {
                if (busy) {
                  return;
                }
                setBusy(true);
                setProblem(null);
                onLimit(request).then(
                  () => {
                    setBusy(false);
                  },
                  (error: unknown) => {
                    setBusy(false);
                    setProblem(
                      strings.status.limitNotChanged(
                        error instanceof Error ? error.message : String(error),
                      ),
                    );
                  },
                );
              }}
            >
              {buttonText}
            </button>
          )}
          {problem !== null && (
            <span role="alert" className="text-danger">
              {problem}
            </span>
          )}
        </span>
      )}
      {mode !== undefined && <span>{strings.status.mode(strings.diagnostics.modes[mode])}</span>}
      <span role="status" className="ml-auto">
        {describe(engine)}
      </span>
    </footer>
  );
}

function describe(engine: EngineStatus): string {
  switch (engine.phase) {
    case "connecting":
      return strings.status.connecting;
    case "connected":
      return strings.status.connected(engine.info.engine_version, engine.hello.protocol);
    case "unavailable":
      return strings.status.unavailable(engine.message);
  }
}
