import type {
  MediaSettings,
  Playlist,
  PlaylistItem,
  PlaylistItemsResult,
  PlaylistPolicy,
  SettingsPatch,
} from "@dlm/protocol";
import { useEffect, useId, useState } from "react";

import type { EngineConnection } from "../bridge/engine";
import { formatCount } from "../state/format";
import { formatSeconds } from "../state/media";
import { strings } from "../strings";
import { button } from "./pages";

const words = strings.settings.playlists;
const POLICIES: readonly PlaylistPolicy[] = ["best_file", "audio_only"];

/** How many items one window of the page shows: a window of a list, as the engine gives one. */
export const ITEMS_WINDOW = 500;

export interface PlaylistsPageProps {
  connection: EngineConnection;
  /** The settings of the media manager as the engine confirmed them; left out by an engine without it. */
  media: MediaSettings | undefined;
  /** Whether the engine lists the capability `media`. */
  served: boolean;
  /** A choice was made: the policy. Sent at once. */
  onChange(patch: SettingsPatch): void;
}

type Listing =
  | { readonly phase: "reading" }
  | { readonly phase: "ready"; readonly playlists: readonly Playlist[] }
  | { readonly phase: "failed"; readonly failure: string };

type Window =
  | { readonly phase: "reading"; readonly id: number; readonly offset: number }
  | {
      readonly phase: "ready";
      readonly id: number;
      readonly offset: number;
      readonly result: PlaylistItemsResult;
    }
  | {
      readonly phase: "failed";
      readonly id: number;
      readonly offset: number;
      readonly failure: string;
    };

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** The title of a playlist as the page names it. */
export function playlistTitle(playlist: Playlist): string {
  return playlist.title ?? words.untitled;
}

/**
 * The Playlists page (Phase 8, subphase 8F; docs/phase-8-plan.md, section 4.9): the policy the
 * items are queued under, the playlists on record with their counts, and the items of the one
 * chosen, windowed as a list is, each to be selected or not; the selection is queued by the
 * engine's line, the playlist refreshed from its source, or removed. The page reads what is on
 * record when it is shown and follows `media.playlist.updated` while it is: a line that goes on
 * is seen here as its items are queued and completed.
 */
export function PlaylistsPage({ connection, media, served, onChange }: PlaylistsPageProps) {
  if (!served || media === undefined) {
    return (
      <section aria-label={strings.settings.pageNames.playlists}>
        <p className="text-content-muted">{words.notServed}</p>
      </section>
    );
  }
  if (media.acknowledged === undefined) {
    return (
      <section aria-label={strings.settings.pageNames.playlists}>
        <p className="text-content-muted">{words.notAcknowledged}</p>
      </section>
    );
  }
  return (
    <section aria-label={strings.settings.pageNames.playlists} className="flex flex-col gap-4">
      <p className="text-xs text-content-muted">{words.intro}</p>
      <Policy media={media} onChange={onChange} />
      <Playlists connection={connection} />
    </section>
  );
}

/** The policy of the playlists: a group of options, sent at once (the Media page has it too). */
function Policy({
  media,
  onChange,
}: {
  media: MediaSettings;
  onChange(patch: SettingsPatch): void;
}) {
  return (
    <fieldset>
      <legend className="mb-1 font-semibold">{words.policy}</legend>
      {POLICIES.map((policy) => (
        <label key={policy} className="flex items-center gap-2 py-0.5">
          <input
            type="radio"
            name="playlist-policy"
            value={policy}
            checked={media.playlist_policy === policy}
            onChange={() => {
              onChange({ media: { playlist_policy: policy } });
            }}
          />
          {words.policies[policy]}
        </label>
      ))}
    </fieldset>
  );
}

/** The playlists on record, and the items of the one chosen. */
function Playlists({ connection }: { connection: EngineConnection }) {
  const [listing, setListing] = useState<Listing>({ phase: "reading" });
  const [chosen, setChosen] = useState<number | null>(null);
  const [view, setView] = useState<Window | null>(null);
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  /** Counts the changes the engine said, so that the items are read again on each. */
  const [changes, setChanges] = useState(0);
  const listHeadingId = useId();
  const itemsHeadingId = useId();

  // The playlists, read when the page is shown and whenever the engine says one changed.
  useEffect(() => {
    let live = true;
    const read = () => {
      connection.call("media.playlist.list").then(
        (result) => {
          if (live) {
            setListing({ phase: "ready", playlists: result.playlists });
          }
        },
        (error: unknown) => {
          if (live) {
            setListing({ phase: "failed", failure: messageOf(error) });
          }
        },
      );
    };
    read();
    let remove: (() => void) | null = null;
    connection
      .on("media.playlist.updated", () => {
        read();
        setChanges((count) => count + 1);
      })
      .then(
        (removal) => {
          if (live) {
            remove = removal;
          } else {
            removal();
          }
        },
        () => undefined,
      );
    return () => {
      live = false;
      remove?.();
    };
  }, [connection]);

  const playlists = listing.phase === "ready" ? listing.playlists : [];
  // The one chosen, or the newest where none is, or none where it is gone.
  const shown =
    playlists.find((playlist) => playlist.id === chosen) ??
    (chosen === null ? playlists[0] : undefined);
  const shownId = shown?.id ?? null;
  const offset = view !== null && view.id === shownId ? view.offset : 0;

  // The items of the playlist shown: one window, read again as the engine says it changed.
  useEffect(() => {
    if (shownId === null) {
      setView(null);
      return undefined;
    }
    let live = true;
    setView((before) =>
      before !== null && before.id === shownId && before.phase === "ready"
        ? before
        : { phase: "reading", id: shownId, offset },
    );
    connection.call("media.playlist.items", { id: shownId, offset, length: ITEMS_WINDOW }).then(
      (result) => {
        if (live) {
          setView({ phase: "ready", id: shownId, offset, result });
        }
      },
      (error: unknown) => {
        if (live) {
          setView({ phase: "failed", id: shownId, offset, failure: messageOf(error) });
        }
      },
    );
    return () => {
      live = false;
    };
  }, [connection, shownId, offset, changes]);

  /** One request about the playlist shown, with what is said after. */
  const act = (asked: Promise<unknown>, after: string) => {
    setBusy(true);
    setProblem(null);
    setSaid("");
    asked.then(
      () => {
        setBusy(false);
        setSaid(after);
      },
      (error: unknown) => {
        setBusy(false);
        setProblem(words.refused(messageOf(error)));
      },
    );
  };

  return (
    <>
      <section aria-labelledby={listHeadingId} className="flex flex-col gap-2">
        <h3 id={listHeadingId} className="font-semibold">
          {words.listHeading}
        </h3>
        {listing.phase === "reading" && <p className="text-content-muted">{words.reading}</p>}
        {listing.phase === "failed" && (
          <p role="alert" className="text-danger">
            {words.notRead(listing.failure)}
          </p>
        )}
        {listing.phase === "ready" && playlists.length === 0 && (
          <p className="text-content-muted">{words.none}</p>
        )}
        {playlists.length > 0 && (
          <ul className="flex flex-col gap-1">
            {playlists.map((playlist) => (
              <li key={playlist.id}>
                <button
                  type="button"
                  aria-pressed={playlist.id === shownId}
                  className="w-full rounded border border-line px-3 py-2 text-left aria-pressed:bg-surface-muted"
                  onClick={() => {
                    setChosen(playlist.id);
                  }}
                >
                  <span className="block font-semibold">{playlistTitle(playlist)}</span>
                  <span className="block text-xs text-content-muted">
                    {words.counts(
                      formatCount(playlist.count),
                      formatCount(playlist.selected),
                      formatCount(playlist.completed),
                      formatCount(playlist.failed),
                      formatCount(playlist.queued),
                    )}
                  </span>
                  <span className="block text-xs text-content-muted">
                    {words.imported(new Date(playlist.imported_at).toLocaleDateString())}
                    {playlist.refreshed_at === undefined
                      ? ""
                      : `, ${words.refreshed(new Date(playlist.refreshed_at).toLocaleDateString())}`}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>
      {shown !== undefined && (
        <section aria-labelledby={itemsHeadingId} className="flex flex-col gap-2">
          <h3 id={itemsHeadingId} className="font-semibold">
            {words.itemsHeading(playlistTitle(shown))}
          </h3>
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              className={button}
              disabled={busy}
              onClick={() => {
                act(connection.call("media.playlist.select", { id: shown.id, selected: true }), "");
              }}
            >
              {words.selectAll}
            </button>
            <button
              type="button"
              className={button}
              disabled={busy}
              onClick={() => {
                act(
                  connection.call("media.playlist.select", { id: shown.id, selected: false }),
                  "",
                );
              }}
            >
              {words.selectNone}
            </button>
            <button
              type="button"
              className={`${button} font-semibold`}
              disabled={busy}
              onClick={() => {
                act(
                  connection.call("media.playlist.enqueue", { id: shown.id }),
                  words.queued(playlistTitle(shown)),
                );
              }}
            >
              {words.queue}
            </button>
            <button
              type="button"
              className={button}
              disabled={busy}
              onClick={() => {
                setSaid(words.refreshing);
                act(
                  connection.call("media.playlist.refresh", { id: shown.id }),
                  words.refreshedSaid(playlistTitle(shown)),
                );
              }}
            >
              {words.refresh}
            </button>
            <button
              type="button"
              className={button}
              disabled={busy}
              onClick={() => {
                const title = playlistTitle(shown);
                act(
                  connection.call("media.playlist.delete", { id: shown.id }),
                  words.removed(title),
                );
              }}
            >
              {words.remove}
            </button>
          </div>
          <p className="text-xs text-content-muted">
            {words.queueNote} {words.removeNote}
          </p>
          <p role="status" className="text-content-muted">
            {said}
          </p>
          {problem !== null && (
            <p role="alert" className="text-danger">
              {problem}
            </p>
          )}
          <Items
            connection={connection}
            view={view !== null && view.id === shown.id ? view : null}
            busy={busy}
            onWindow={(next) => {
              setView({ phase: "reading", id: shown.id, offset: next });
            }}
            onProblem={(reason) => {
              setProblem(words.refused(reason));
            }}
          />
        </section>
      )}
    </>
  );
}

/** One window of the items of the playlist shown, each with its box. */
function Items({
  connection,
  view,
  busy,
  onWindow,
  onProblem,
}: {
  connection: EngineConnection;
  view: Window | null;
  busy: boolean;
  onWindow(offset: number): void;
  onProblem(reason: string): void;
}) {
  if (view === null || view.phase === "reading") {
    return <p className="text-content-muted">{words.itemsReading}</p>;
  }
  if (view.phase === "failed") {
    return (
      <p role="alert" className="text-danger">
        {words.itemsNotRead(view.failure)}
      </p>
    );
  }
  const { result, offset, id } = view;
  if (result.total === 0) {
    return <p className="text-content-muted">{words.noItems}</p>;
  }
  const last = Math.min(offset + result.items.length, result.total);
  return (
    <div className="flex flex-col gap-2">
      {result.total > ITEMS_WINDOW && (
        <div className="flex items-center gap-2 text-sm">
          <button
            type="button"
            className={button}
            disabled={offset === 0}
            onClick={() => {
              onWindow(Math.max(0, offset - ITEMS_WINDOW));
            }}
          >
            {words.earlier}
          </button>
          <span>
            {words.window(formatCount(offset + 1), formatCount(last), formatCount(result.total))}
          </span>
          <button
            type="button"
            className={button}
            disabled={last >= result.total}
            onClick={() => {
              onWindow(offset + ITEMS_WINDOW);
            }}
          >
            {words.later}
          </button>
        </div>
      )}
      <ol className="flex flex-col divide-y divide-line text-sm">
        {result.items.map((item) => (
          <Row
            key={item.position}
            item={item}
            busy={busy}
            onSelect={(selected) => {
              connection
                .call("media.playlist.select", { id, positions: [item.position], selected })
                .catch((error: unknown) => {
                  onProblem(messageOf(error));
                });
            }}
          />
        ))}
      </ol>
    </div>
  );
}

function Row({
  item,
  busy,
  onSelect,
}: {
  item: PlaylistItem;
  busy: boolean;
  onSelect(selected: boolean): void;
}) {
  const title = item.title ?? item.url;
  return (
    <li className="flex flex-wrap items-center gap-3 py-1">
      <input
        type="checkbox"
        aria-label={words.select(title)}
        checked={item.selected}
        disabled={busy}
        onChange={(event) => {
          onSelect(event.target.checked);
        }}
      />
      <span className="w-10 shrink-0 text-right tabular-nums text-content-muted">
        {formatCount(item.position + 1)}
      </span>
      <span className="min-w-0 flex-1 truncate" title={title}>
        {title}
      </span>
      {item.duration !== undefined && (
        <span className="shrink-0 tabular-nums text-content-muted">
          {formatSeconds(item.duration)}
        </span>
      )}
      <span className="w-28 shrink-0 text-right text-content-muted">
        {words.states[item.state]}
        {item.download === undefined ? "" : ` (${words.download(formatCount(item.download))})`}
      </span>
      {item.failure_code !== undefined && (
        <span
          className="basis-full truncate pl-14 text-xs text-danger"
          title={words.failure(item.failure_code, item.failure_detail)}
        >
          {words.failure(item.failure_code, item.failure_detail)}
        </span>
      )}
    </li>
  );
}
