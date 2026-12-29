import type { EngineInfo, SnapshotEntry, SnapshotsResult } from "@dlm/protocol";
import { useEffect, useId, useState } from "react";

import type { EngineConnection } from "../bridge/engine";
import { formatBytes, formatMoment } from "../state/format";
import { strings } from "../strings";
import { button } from "./pages";

const words = strings.settings.restore;

type Listing =
  | { readonly phase: "reading" }
  | { readonly phase: "read"; readonly listed: SnapshotsResult }
  | { readonly phase: "failed"; readonly failure: string };

/** What the engine last said to a word of this page: that it was done, or why not. */
type Said = { readonly kind: "done" | "refused"; readonly text: string };

/**
 * The copies of the database, listed and put back (Phase 11, subphase 11D;
 * docs/phase-11-plan.md, section 4.6; docs/api.md, section 1.31): a fold of the Storage page.
 * The list is read once when the page opens (`snapshots.list`); a copy is put in the
 * database's place only at the next start of the engine, and only after the question was
 * answered here (`snapshots.restore`), with the database of now moved aside beside it. The
 * word can be taken back until the engine starts. After a start that moved a damaged database
 * aside, the newest copy of that database is offered first.
 */
export function Snapshots({
  connection,
  served,
  info,
}: {
  connection: EngineConnection;
  /** Whether the engine lists the capability `snapshots`. */
  served: boolean;
  /** What the engine says of itself, for a database moved aside or put back at this start. */
  info: EngineInfo | null;
}) {
  const [listing, setListing] = useState<Listing>({ phase: "reading" });
  const [asking, setAsking] = useState<SnapshotEntry | null>(null);
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<Said | null>(null);
  const headingId = useId();
  const questionId = useId();

  useEffect(() => {
    if (!served) {
      return;
    }
    let live = true;
    setListing({ phase: "reading" });
    connection.call("snapshots.list").then(
      (listed) => {
        if (live) {
          setListing({ phase: "read", listed });
        }
      },
      (error: unknown) => {
        if (live) {
          setListing({ phase: "failed", failure: messageOf(error) });
        }
      },
    );
    return () => {
      live = false;
    };
  }, [connection, served]);

  /** Sends the word, and keeps what the engine answered: the copy that is to be put back, or none. */
  const send = (entry: SnapshotEntry | null, done: string) => {
    setBusy(true);
    setSaid(null);
    connection
      .call(
        "snapshots.restore",
        entry === null
          ? { of_the_database_moved_aside: false }
          : { name: entry.name, of_the_database_moved_aside: entry.of_the_database_moved_aside },
      )
      .then(
        (answer) => {
          setBusy(false);
          setAsking(null);
          setListing((before) =>
            before.phase === "read"
              ? {
                  phase: "read",
                  listed: {
                    snapshots: before.listed.snapshots,
                    ...(answer.restore_at_next_start === undefined
                      ? {}
                      : { restore_at_next_start: answer.restore_at_next_start }),
                  },
                }
              : before,
          );
          setSaid({ kind: "done", text: done });
        },
        (error: unknown) => {
          setBusy(false);
          setAsking(null);
          setSaid({ kind: "refused", text: words.refused(messageOf(error)) });
        },
      );
  };

  const restoredNote = noteOf(info);
  if (!served) {
    return (
      <section aria-labelledby={headingId} className="flex flex-col gap-2">
        <h3 id={headingId} className="font-semibold">
          {words.heading}
        </h3>
        {restoredNote}
        <p className="text-content-muted">{words.notServed}</p>
      </section>
    );
  }

  const pending = listing.phase === "read" ? listing.listed.restore_at_next_start : undefined;
  const snapshots = listing.phase === "read" ? listing.listed.snapshots : [];
  const newestOfTheMovedAside =
    info?.database_moved_aside === undefined
      ? undefined
      : snapshots.find((entry) => entry.of_the_database_moved_aside);

  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-2">
      <h3 id={headingId} className="font-semibold">
        {words.heading}
      </h3>
      <p className="text-xs text-content-muted">{words.intro}</p>
      {restoredNote}
      {listing.phase === "reading" && <p role="status">{words.reading}</p>}
      {listing.phase === "failed" && (
        <p role="alert" className="text-danger">
          {words.notRead(listing.failure)}
        </p>
      )}
      {pending !== undefined && (
        <div role="note" className="rounded border border-line p-2">
          <p>{words.pending(formatMoment(pending.made_at))}</p>
          <button
            type="button"
            className={`${button} mt-2`}
            disabled={busy}
            onClick={() => {
              send(null, words.withdrawn);
            }}
          >
            {words.withdraw}
          </button>
        </div>
      )}
      {newestOfTheMovedAside !== undefined && pending === undefined && (
        <div role="note" className="rounded border border-line p-2">
          <p>{words.movedAsideOffer(formatMoment(newestOfTheMovedAside.made_at))}</p>
          <button
            type="button"
            className={`${button} mt-2`}
            disabled={busy || asking !== null}
            onClick={() => {
              setAsking(newestOfTheMovedAside);
            }}
          >
            {words.putBack(formatMoment(newestOfTheMovedAside.made_at))}
          </button>
        </div>
      )}
      {asking !== null && (
        <div role="group" aria-labelledby={questionId} className="rounded border border-line p-2">
          <p id={questionId}>{words.question(formatMoment(asking.made_at))}</p>
          <div className="mt-2 flex flex-wrap gap-2">
            <button
              type="button"
              className={button}
              disabled={busy}
              onClick={() => {
                send(asking, words.asked(formatMoment(asking.made_at)));
              }}
            >
              {words.confirm}
            </button>
            <button
              type="button"
              className={button}
              disabled={busy}
              onClick={() => {
                setAsking(null);
              }}
            >
              {words.cancel}
            </button>
          </div>
        </div>
      )}
      {listing.phase === "read" && snapshots.length === 0 && (
        <p className="text-content-muted">{words.none}</p>
      )}
      {snapshots.length > 0 && (
        <ul aria-label={words.list} className="flex flex-col gap-1">
          {snapshots.map((entry) => {
            const moment = formatMoment(entry.made_at);
            return (
              <li
                key={`${entry.of_the_database_moved_aside ? "aside" : "own"}-${entry.name}`}
                className="flex flex-wrap items-center gap-3"
              >
                <span className="tabular-nums">
                  {words.entry(moment, formatBytes(entry.bytes))}
                  {entry.of_the_database_moved_aside ? ` (${words.ofTheMovedAside})` : ""}
                </span>
                <button
                  type="button"
                  className={button}
                  aria-label={words.putBack(moment)}
                  disabled={busy || asking !== null || pending?.name === entry.name}
                  onClick={() => {
                    setAsking(entry);
                  }}
                >
                  {words.putBack(moment)}
                </button>
              </li>
            );
          })}
        </ul>
      )}
      {said !== null && (
        <p role={said.kind === "refused" ? "alert" : "status"} className="text-sm">
          {said.text}
        </p>
      )}
    </section>
  );
}

/** What this start made of a copy the user asked for, where it was asked for one. */
function noteOf(info: EngineInfo | null) {
  const restored = info?.database_restored;
  if (restored === undefined) {
    return null;
  }
  return (
    <p role="note" className="text-sm">
      {restored.replaced === undefined
        ? words.notRestoredNote(restored.snapshot, restored.problem ?? words.noReason)
        : words.restoredNote(momentOfName(restored.snapshot), restored.replaced)}
    </p>
  );
}

/**
 * The moment a copy was made at, from its path: `snapshot-<seconds>.sqlite3`. The path itself
 * where the name is not of that form.
 */
function momentOfName(path: string): string {
  const match = /snapshot-(\d{1,12})\.sqlite3$/.exec(path);
  return match?.[1] === undefined ? path : formatMoment(Number(match[1]) * 1_000);
}

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
