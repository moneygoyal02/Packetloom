import type { DownloadDetail, HistoryEntry, MediaChapter, MediaRow } from "@dlm/protocol";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useStore } from "zustand";
import type { OpenItem } from "../bridge/shell";
import type { DetailStore } from "../state/detailStore";
import { formatCount, formatBytes, formatMoment } from "../state/format";
import { formatSeconds, type Thumbnails } from "../state/media";
import { nameOf } from "../state/names";
import { strings } from "../strings";
import { Actions, Edit, button } from "./Actions";

const words = strings.detail;
export type PickFolder = (title: string, startIn?: string) => Promise<string | null>;
interface Props {
  store: DetailStore;
  /** Opens the file of the download or its folder. Left out where the shell does not open any. */
  openItem?: OpenItem | undefined;
  pickFolder: PickFolder | undefined;
  /** The thumbnails of the media the downloads are (Phase 8, subphase 8D). Left out: none shown. */
  thumbnails?: Thumbnails | undefined;
}

export function DetailPanel({ store, pickFolder, openItem, thumbnails }: Props) {
  const { id, detail, busy, failure, notice, problem } = useStore(store.state);
  const dialog = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const panel = dialog.current;
    if (!panel) return;
    panel.showModal();
    return () => panel.close();
  }, [id]);
  if (id === null) return null;
  return (
    <dialog
      ref={dialog}
      aria-label={words.title}
      className="m-auto w-[42rem] max-w-[96vw] rounded-lg bg-surface text-content shadow-xl"
      onCancel={(event) => {
        event.preventDefault();
        store.open(null);
      }}
    >
      <div className="flex max-h-[90vh] flex-col">
        <header className="flex items-center gap-4 border-b border-line px-5 py-3">
          <div className="min-w-0 flex-1">
            <h2 className="text-xs text-content-muted">
              {words.title} · {id}
            </h2>
            {detail && (
              <h3 className="truncate text-lg font-semibold" title={nameOf(detail.download)}>
                {nameOf(detail.download)}
              </h3>
            )}
          </div>
          {detail && (
            <span className="text-accent">{strings.list.states[detail.download.state]}</span>
          )}
          <button type="button" className={button} onClick={() => store.open(null)}>
            {strings.ask.close}
          </button>
        </header>
        <div className="px-5 [overflow-wrap:anywhere]">
          <p role="status" className="text-accent select-text">
            {busy ? words.busy : notice}
          </p>
          {problem && (
            <p role="alert" className="text-danger">
              {problem}
            </p>
          )}
        </div>
        <div key={id} className="space-y-4 overflow-y-auto px-5 py-4 [overflow-wrap:anywhere]">
          {failure !== null ? (
            <p role="alert">
              {failure}{" "}
              <button className={button} onClick={() => store.refresh()}>
                {words.retry}
              </button>
            </p>
          ) : !detail ? (
            strings.list.reading
          ) : (
            <>
              <Actions
                key={JSON.stringify([
                  detail.download.attention,
                  detail.download.error,
                  detail.download.url,
                  detail.generation,
                ])}
                detail={detail}
                busy={busy}
                submit={(change) => void store.change(detail, change)}
              />
              <Opening detail={detail} openItem={openItem} />
              {detail.download.media !== undefined && (
                <Media id={id} media={detail.download.media} thumbnails={thumbnails} />
              )}
              {detail.chapters !== undefined && <Chapters chapters={detail.chapters} />}
              <Saved detail={detail} />
              <section className="rounded border border-line p-3">
                <h3 className="font-semibold">{words.integrity}</h3>
                <p className={detail.download.integrity === "mismatch" ? "text-danger" : ""}>
                  {words.levels[detail.download.integrity]}
                </p>
                {detail.reference_digest && (
                  <p>
                    {words.reference} · {words.origins[detail.reference_digest.origin]}
                    <br />
                    <code>{detail.reference_digest.digest}</code>
                  </p>
                )}
                {detail.computed_digest && (
                  <p>
                    {words.actual}
                    <br />
                    <code>{detail.computed_digest}</code>
                  </p>
                )}
                {detail.download.state === "completed" && (
                  <button
                    className={button}
                    disabled={busy}
                    onClick={() => void store.change(detail, { compute: true })}
                  >
                    {words.compute}
                  </button>
                )}
              </section>
              <Facts detail={detail} />
              <Edit
                detail={detail}
                busy={busy}
                pickFolder={pickFolder}
                submit={(change) => void store.change(detail, change)}
              />
              <section>
                <h3 className="mb-2 font-semibold">{words.history}</h3>
                {detail.history.length === 0 && <p>{words.noHistory}</p>}
                <ol className="divide-y divide-line text-sm">
                  {detail.history.map((entry, index) => (
                    <li key={index} className="flex gap-4 py-1">
                      <span className="shrink-0 tabular-nums text-content-muted">
                        {formatMoment(entry.at)}
                      </span>
                      {historyText(entry)}
                    </li>
                  ))}
                </ol>
              </section>
            </>
          )}
        </div>
      </div>
    </dialog>
  );
}

/**
 * What is on record of the media the download is (Phase 8, subphase 8D): the title, the
 * creator, the duration, the resolution and the kind, with the picture, asked for once this
 * panel shows the download and kept in memory by the page.
 */
function Media({
  id,
  media,
  thumbnails,
}: {
  id: number;
  media: MediaRow;
  thumbnails: Thumbnails | undefined;
}) {
  const [picture, setPicture] = useState<string | null | undefined>(() => thumbnails?.shown(id));
  useEffect(() => {
    if (thumbnails === undefined) {
      return undefined;
    }
    let live = true;
    void thumbnails.ask(id).then((had) => {
      if (live) {
        setPicture(had);
      }
    });
    return () => {
      live = false;
    };
  }, [id, thumbnails]);
  const facts: [string, string][] = [
    [words.media.title, media.title ?? words.unknown],
    [words.media.creator, media.creator ?? words.unknown],
    [
      words.media.duration,
      media.duration === undefined ? words.unknown : formatSeconds(media.duration),
    ],
    [words.media.resolution, media.resolution ?? words.unknown],
    [words.media.kind, words.media.kinds[media.kind]],
    [
      words.media.transfer,
      media.delegated === true ? words.media.byTheTool : words.media.byTheEngine,
    ],
  ];
  return (
    <section className="rounded border border-line p-3">
      <h3 className="font-semibold">{words.media.heading}</h3>
      <div className="mt-2 flex gap-4">
        {typeof picture === "string" && (
          <img
            src={picture}
            alt={words.media.picture}
            className="h-24 w-auto shrink-0 rounded object-contain"
          />
        )}
        <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1">
          {facts.map(([name, value]) => (
            <div key={name} className="contents">
              <dt className="text-content-muted">{name}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
      </div>
    </section>
  );
}

/**
 * The chapters of a long mix, as the probe found them and the record keeps them (Phase 8,
 * subphase 8F): each with where it begins, where it ends if the source said, and its title.
 * Splitting by chapter is a later version's.
 */
function Chapters({ chapters }: { chapters: readonly MediaChapter[] }) {
  return (
    <section className="rounded border border-line p-3">
      <h3 className="font-semibold">{words.chapters.heading(formatCount(chapters.length))}</h3>
      <ol className="mt-2 max-h-48 overflow-auto text-sm">
        {chapters.map((chapter, index) => (
          <li key={index} className="flex gap-3 py-0.5">
            <span className="shrink-0 tabular-nums text-content-muted">
              {chapter.end === undefined
                ? formatSeconds(chapter.start)
                : words.chapters.span(formatSeconds(chapter.start), formatSeconds(chapter.end))}
            </span>
            <span className="min-w-0 [overflow-wrap:anywhere]">
              {chapter.title ?? words.chapters.untitled(formatCount(index + 1))}
            </span>
          </li>
        ))}
      </ol>
      <p className="mt-1 text-xs text-content-muted">{words.chapters.note}</p>
    </section>
  );
}

function historyText(entry: HistoryEntry) {
  return [
    words.kinds[entry.kind],
    entry.state && strings.list.states[entry.state],
    entry.bytes !== undefined && formatBytes(entry.bytes),
    entry.error && words.errors[entry.error],
    entry.attention && entry.attention.replaceAll("_", " "),
    entry.answer && words.answers[entry.answer],
    entry.integrity && words.levels[entry.integrity],
    entry.note && words.notes[entry.note],
  ]
    .filter(Boolean)
    .join(" · ");
}

/** Only checkpointed ranges, never the live progress or an estimate of the missing tail. */
function Saved({ detail }: { detail: DownloadDetail }) {
  const { download, parts } = detail;
  const size = download.total_size;
  const saved = words.saved(
    formatBytes(download.downloaded_size),
    size === undefined ? words.unknown : formatBytes(size),
  );
  return (
    <section>
      <div className="flex justify-between">
        <h3 className="font-semibold">{words.disk}</h3>
        <span>{saved}</span>
      </div>
      {size !== undefined && size > 0 && (
        <div
          role="img"
          aria-label={saved}
          className="relative my-2 h-3 overflow-hidden rounded bg-surface-muted ring-1 ring-line"
        >
          {parts.map(({ start, length }) => (
            <span
              key={start}
              className="absolute inset-y-0 bg-accent"
              style={{ left: `${(start / size) * 100}%`, width: `${(length / size) * 100}%` }}
              title={words.part(formatCount(start), formatCount(start + length - 1))}
            />
          ))}
        </div>
      )}
      {parts.length > 0 && (
        <details>
          <summary className="cursor-pointer text-content-muted">
            {words.ranges} · {formatCount(parts.length)}
          </summary>
          {parts.map(({ start, length }) => (
            <p key={start}>{words.part(formatCount(start), formatCount(start + length - 1))}</p>
          ))}
        </details>
      )}
    </section>
  );
}

/**
 * Where a download came from, where a browser handed it over: the browser's name, and whether
 * the download asks with the browser's session (Phase 8, subphase 8B). Nothing for a download
 * the user added.
 */
function originOf(origin: DownloadDetail["download"]["origin"]): string | undefined {
  if (origin?.kind !== "browser") return undefined;
  const browser = strings.settings.browsers.names[origin.browser ?? "other"];
  return origin.session === true ? words.withSession(browser) : browser;
}

function Facts({ detail }: { detail: DownloadDetail }) {
  const row = detail.download;
  const columns = strings.list.columns;
  const options = strings.options;
  const facts: [string, string | undefined][] = [
    [words.address, row.url],
    [words.final, detail.final_url],
    [options.referrer, detail.referrer],
    [strings.folder.label, row.folder],
    [words.partial, detail.partial_path],
    [words.type, row.content_type],
    [words.identity, words.identities[detail.identity]],
    [words.ranges, words[row.range_support]],
    [options.priority, options.priorityOptions[row.priority]],
    [options.connections, detail.max_connections?.toString()],
    [options.conflict, options.conflictOptions[detail.conflict_policy]],
    [
      options.sizeCap,
      detail.size_cap === undefined ? undefined : String(detail.size_cap / 1048576),
    ],
    [words.generation, String(detail.generation)],
    [words.retries, String(detail.retry_count)],
    [words.next, row.next_retry_at === undefined ? undefined : formatMoment(row.next_retry_at)],
    [columns.added, formatMoment(row.added_at)],
    [
      columns.completed,
      row.completed_at === undefined ? undefined : formatMoment(row.completed_at),
    ],
    [words.private, detail.private_allowed ? words.yes : words.no],
    [words.stored, detail.credentials_stored ? words.yes : words.no],
    [words.origin, originOf(row.origin)],
  ];
  return (
    <section>
      <h3 className="mb-1 font-semibold">{words.summary}</h3>
      {detail.runs_when_opened && (
        <p className="text-danger">
          {detail.hides_an_executable ? words.disguised : words.executes}
        </p>
      )}
      <dl>
        {facts.map(
          ([label, value]) =>
            value !== undefined && (
              <div key={label} className="grid grid-cols-[35%_1fr] gap-2 py-0.5">
                <dt className="text-content-muted">{label}</dt>
                <dd>
                  <bdi>{value}</bdi>
                </dd>
              </div>
            ),
        )}
      </dl>
    </section>
  );
}

/**
 * The two buttons that open: the file, once the download is completed, and its folder. The
 * shell is told the number of the download and which of the two is meant, and nothing else;
 * what it says where it opened nothing is shown below the buttons.
 */
function Opening({ detail, openItem }: { detail: DownloadDetail; openItem: Props["openItem"] }) {
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const row = detail.download;
  const labels = strings.opening;
  const action = (target: "file" | "folder") => {
    if (!openItem || busy) return;
    setProblem(null);
    setBusy(true);
    void openItem(row.id, target)
      .catch((error: unknown) => setProblem(String(error)))
      .finally(() => setBusy(false));
  };
  return (
    <section>
      <div className="flex gap-2">
        <button
          className={button}
          disabled={!openItem || busy || row.state !== "completed"}
          title={row.state !== "completed" ? labels.unfinished : undefined}
          onClick={() => action("file")}
        >
          {labels.file}
        </button>
        <button className={button} disabled={!openItem || busy} onClick={() => action("folder")}>
          {labels.folder}
        </button>
      </div>
      {!openItem && <p className="mt-1 text-xs text-content-muted">{labels.unsupported}</p>}
      {problem && (
        <p className="text-danger" role="alert">
          {problem}
        </p>
      )}
    </section>
  );
}
