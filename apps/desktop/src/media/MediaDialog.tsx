import type {
  DownloadSummary,
  MediaEnqueueParams,
  MediaFormat,
  MediaItem,
  MediaProbeResult,
  PlaylistPreview,
} from "@dlm/protocol";
import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { useStore } from "zustand";

import type { AddingContext } from "../add/AddDialog";
import { FolderField } from "../add/FolderField";
import { SortingFields } from "../add/SortingFields";
import { Acknowledgement } from "../settings/MediaPage";
import { folderShown } from "../state/adding";
import { formatBytes, formatCount } from "../state/format";
import {
  categoryFor,
  enqueueMedia,
  formatSeconds,
  importPlaylist,
  probeMedia,
  queueable,
  titleOf,
} from "../state/media";
import { strings } from "../strings";

const words = strings.media;

/** What the Media dialog is opened with. */
export interface MediaOpening {
  /** The address the field begins with: what was offered or typed. None: the user gives it. */
  readonly address: string;
  /**
   * The media of the page a browser offered from the popup of its extension (subphase 8G):
   * who offered it, and the addresses of its media elements, which the dialog lists to be
   * added as plain downloads. Nothing else of the page: the offer carries no title (D150).
   */
  readonly offered?: OfferedMedia | undefined;
}

/** What a browser found on a page, as the Media dialog lists it. */
export interface OfferedMedia {
  /** The browser, by its name for the user. */
  readonly browser: string;
  /** The addresses of the media elements of the page, each once. */
  readonly urls: readonly string[];
}

/** What the Media dialog needs of the page around it, beside what the dialogs that add need. */
export interface MediaContext extends AddingContext {
  /** Records that the user acknowledged the Media page's words (Decision M). */
  acknowledge(): Promise<void>;
  /** Opens the Media page of the settings, where the tools are fetched. */
  openMediaPage(): void;
  /** Opens the Playlists page of the settings, where an imported playlist is (subphase 8F). */
  openPlaylistsPage(): void;
  /**
   * Takes the addresses of media a browser found to the dialog for many addresses, where the
   * user adds them as plain downloads, or not (subphase 8G).
   */
  addAsPlainDownloads(offered: OfferedMedia): void;
}

export interface MediaDialogProps extends MediaContext {
  /** What the dialog is opened with. `null`: it is closed. */
  opened: MediaOpening | null;
  /** The download was put on record. */
  onAdded(row: DownloadSummary): void;
  onClose(): void;
}

const FIELD = "w-full rounded border border-line bg-surface px-2 py-1";
const BUTTON = "rounded border border-line px-3 py-1";

/**
 * The Media dialog (Phase 8, subphase 8D; docs/phase-8-plan.md, section 4.7): the address of a
 * page, which the engine has yt-dlp look up on the user's word; what the page holds, with its
 * formats as a table to choose from, or that it is a playlist; the queue, the category the kind
 * of the item proposes, and the folder, as the Add dialog has them; and "Add". The words of
 * the Media page are acknowledged here where they have not been (Decision M).
 *
 * **Nothing is looked up until the user says so,** and nothing is added until they say so
 * again. The dialog is made anew each time it opens.
 */
export function MediaDialog({ opened, onClose, ...form }: MediaDialogProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const open = opened !== null;

  useEffect(() => {
    const element = dialog.current;
    if (element === null) {
      return;
    }
    if (open && !element.open) {
      element.showModal();
    } else if (!open && element.open) {
      element.close();
    }
  }, [open]);

  return (
    <dialog
      ref={dialog}
      aria-labelledby={titleId}
      onClose={onClose}
      className="m-auto max-h-[94vh] w-[44rem] max-w-[94vw] overflow-auto rounded border border-line bg-surface p-5 text-content"
    >
      {opened !== null && (
        <MediaForm
          {...form}
          opened={opened}
          titleId={titleId}
          onCancel={() => dialog.current?.close()}
        />
      )}
    </dialog>
  );
}

/** What is known of the page at the address in the field. */
type Looked =
  | { readonly phase: "not_asked" }
  | { readonly phase: "asking"; readonly of: string }
  | { readonly phase: "said"; readonly of: string; readonly said: MediaProbeResult }
  | {
      readonly phase: "refused";
      readonly of: string;
      readonly code: string;
      readonly reason: string;
    };

interface MediaFormProps extends MediaContext {
  opened: MediaOpening;
  titleId: string;
  onAdded(row: DownloadSummary): void;
  onCancel(): void;
}

function MediaForm({
  opened,
  titleId,
  connection,
  settings,
  info,
  pickFolder,
  rememberFolder,
  records,
  acknowledge,
  openMediaPage,
  openPlaylistsPage,
  addAsPlainDownloads,
  onAdded,
  onCancel,
}: MediaFormProps) {
  const [shown] = useState(() => folderShown(settings, info));
  const [address, setAddress] = useState(opened.address);
  const [looked, setLooked] = useState<Looked>({ phase: "not_asked" });
  const [format, setFormat] = useState<string | null>(null);
  const [audioOnly, setAudioOnly] = useState(false);
  const [folder, setFolder] = useState(shown.folder);
  const [folderTouched, setFolderTouched] = useState(false);
  const [remember, setRemember] = useState(false);
  const [queue, setQueue] = useState<number | null>(null);
  const [category, setCategory] = useState<number | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [folderProblem, setFolderProblem] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [notAdded, setNotAdded] = useState<string | null>(null);
  const [acknowledging, setAcknowledging] = useState(false);
  /** The import of the playlist at the address: asked, or refused with why. */
  const [importing, setImporting] = useState<{ busy: boolean; problem: string | null }>({
    busy: false,
    problem: null,
  });
  const queues = useStore(records.queues.state);
  const categories = useStore(records.categories.state);
  const addressField = useRef<HTMLInputElement>(null);
  /** The words to acknowledge, where they are shown: the keys begin on their button. */
  const acknowledgement = useRef<HTMLDivElement>(null);
  /** Counts the questions, so that an answer for an earlier address is dropped. */
  const question = useRef(0);
  /** Whether the dialog is still there: an answer that comes after it has closed is dropped. */
  const here = useRef(true);
  const addressId = useId();
  const addressNoteId = useId();
  const itemId = useId();
  const formatsId = useId();
  const offeredId = useId();

  const served = info?.capabilities.includes("media") === true;
  const media = settings?.media;
  const acknowledged = media?.acknowledged !== undefined;
  const item =
    looked.phase === "said" && looked.said.kind === "single" ? looked.said.item : undefined;
  const playlist =
    looked.phase === "said" && looked.said.kind === "playlist" ? looked.said.playlist : undefined;

  // The category the kind of the item proposes, and with it the folder of that category, until
  // the user chooses another (docs/phase-6-plan.md, section 4.6).
  const proposed = item === undefined ? undefined : categoryFor(item.kind, categories.rows);
  const sortedInto = category ?? proposed ?? null;
  const ofTheCategory =
    sortedInto === null ? undefined : categories.rows.find((one) => one.id === sortedInto);
  const categoryFolder = ofTheCategory?.folder;
  useEffect(() => {
    if (folderTouched) {
      return;
    }
    setFolder(categoryFolder ?? shown.folder);
  }, [categoryFolder, folderTouched, shown.folder]);
  const folderOfCategory =
    !folderTouched && categoryFolder !== undefined && ofTheCategory !== undefined
      ? ofTheCategory.name
      : null;

  /**
   * Asks the engine what the page at `url` is, whatever is known of it. A format chosen
   * before is kept where the page still offers it, and let go of where it does not.
   */
  const ask = (url: string) => {
    question.current += 1;
    const mine = question.current;
    setLooked({ phase: "asking", of: url });
    void probeMedia(connection, url).then((outcome) => {
      if (!here.current || question.current !== mine) {
        return;
      }
      if (outcome.kind === "said") {
        const offered = outcome.said.item?.formats ?? [];
        setFormat((chosen) =>
          chosen !== null && offered.some((candidate) => candidate.id === chosen) ? chosen : null,
        );
        setLooked({ phase: "said", of: url, said: outcome.said });
      } else {
        setLooked({ phase: "refused", of: url, code: outcome.code, reason: outcome.message });
      }
    });
  };

  /** Asks the engine what the page is, unless that is known or being asked. */
  const lookUp = (text: string) => {
    const url = text.trim();
    if (url === "") {
      setProblem(words.addressMissing);
      addressField.current?.focus();
      return;
    }
    if ((looked.phase === "asking" || looked.phase === "said") && looked.of === url) {
      return;
    }
    setProblem(null);
    setNotAdded(null);
    setFormat(null);
    ask(url);
  };

  // The keys begin in the address, or on the words to acknowledge while those stand. An
  // address the dialog was opened with was offered: the engine is asked about it at once,
  // where the words were acknowledged.
  const begin = useRef(() => {
    if (acknowledged) {
      addressField.current?.focus();
    } else {
      acknowledgement.current?.querySelector("button")?.focus();
    }
    if (opened.address.trim() !== "" && acknowledged && served) {
      lookUp(opened.address);
    }
  });
  useEffect(() => {
    here.current = true;
    begin.current();
    return () => {
      here.current = false;
    };
  }, []);

  const submit = async () => {
    if (sending || item === undefined) {
      return;
    }
    const into = folder.trim();
    if (into === "") {
      setFolderProblem(strings.folder.missing);
      return;
    }
    setNotAdded(null);
    setSending(true);
    try {
      if (remember && !(shown.source === "setting" && shown.folder === into)) {
        try {
          await rememberFolder(into);
        } catch (error) {
          if (here.current) {
            setFolderProblem(
              strings.folder.notRemembered(error instanceof Error ? error.message : String(error)),
            );
          }
          return;
        }
      }
      const params: MediaEnqueueParams = {
        url: looked.phase === "said" ? looked.of : address.trim(),
        audio_only: audioOnly,
        folder: into,
        ...(format === null ? {} : { format }),
        ...(queue === null ? {} : { queue }),
        ...(sortedInto === null ? {} : { category: sortedInto }),
      };
      const outcome = await enqueueMedia(connection, params);
      if (!here.current) {
        return;
      }
      if (outcome.kind === "added") {
        onAdded(outcome.row);
      } else if (outcome.code === "not_found" && looked.phase === "said") {
        // The engine keeps the fifty items probed most recently (subphase 8E): this one was
        // pushed out meanwhile, and is looked up again, with the format chosen kept.
        setNotAdded(words.lookedUpAgain);
        ask(looked.of);
      } else {
        setNotAdded(
          outcome.code === "unsupported" ? words.notServedYet : words.notAdded(outcome.message),
        );
      }
    } finally {
      if (here.current) {
        setSending(false);
      }
    }
  };

  const onSubmit = (event: FormEvent) => {
    event.preventDefault();
    if (item === undefined) {
      lookUp(address);
    } else {
      void submit();
    }
  };

  /** Has the engine import the playlist at the address, and opens the Playlists page. */
  const importThePlaylist = () => {
    if (importing.busy || looked.phase !== "said") {
      return;
    }
    setImporting({ busy: true, problem: null });
    void importPlaylist(connection, looked.of).then((outcome) => {
      if (!here.current) {
        return;
      }
      if (outcome.kind === "imported") {
        setImporting({ busy: false, problem: null });
        openPlaylistsPage();
      } else {
        setImporting({
          busy: false,
          problem:
            outcome.code === "conflict"
              ? words.playlist.onRecord(outcome.message)
              : words.playlist.notImported(outcome.message),
        });
      }
    });
  };

  if (!served || media === undefined) {
    return (
      <div>
        <h2 id={titleId} className="text-lg font-semibold">
          {words.title}
        </h2>
        <p className="mt-3 text-content-muted">{words.notServed}</p>
        <div className="mt-5 flex justify-end">
          <button type="button" className={BUTTON} onClick={onCancel}>
            {words.cancel}
          </button>
        </div>
      </div>
    );
  }

  return (
    <form noValidate autoComplete="off" onSubmit={onSubmit}>
      <h2 id={titleId} className="text-lg font-semibold">
        {words.title}
      </h2>

      {!acknowledged && (
        <div ref={acknowledgement} className="mt-3 rounded border border-line p-3">
          <Acknowledgement
            media={media}
            onChange={() => {
              setAcknowledging(true);
              void acknowledge().finally(() => {
                if (here.current) {
                  setAcknowledging(false);
                }
              });
            }}
          />
          {acknowledging && <p className="mt-1 text-xs text-content-muted">…</p>}
        </div>
      )}

      <div className="mt-4">
        <label htmlFor={addressId} className="mb-1 block text-content-muted">
          {words.address}
        </label>
        <div className="flex gap-2">
          <input
            ref={addressField}
            id={addressId}
            type="text"
            inputMode="url"
            className={FIELD}
            value={address}
            autoComplete="off"
            autoCapitalize="off"
            spellCheck={false}
            aria-describedby={addressNoteId}
            aria-invalid={problem === null ? undefined : true}
            disabled={!acknowledged}
            onChange={(event) => {
              setAddress(event.target.value);
              setProblem(null);
              if (looked.phase !== "not_asked" && looked.of !== event.target.value.trim()) {
                question.current += 1;
                setLooked({ phase: "not_asked" });
                setFormat(null);
              }
            }}
          />
          <button
            type="button"
            className={`${BUTTON} shrink-0 whitespace-nowrap`}
            disabled={!acknowledged || looked.phase === "asking"}
            onClick={() => {
              lookUp(address);
            }}
          >
            {looked.phase === "asking" ? words.probing : words.probe}
          </button>
        </div>
        <p id={addressNoteId} className="mt-1 text-xs text-content-muted">
          {words.addressNote}
        </p>
        {problem !== null && (
          <p role="alert" className="mt-1 text-danger">
            {problem}
          </p>
        )}
      </div>

      {opened.offered !== undefined && (
        <Offered
          headingId={offeredId}
          offered={opened.offered}
          onAddPlain={() => {
            if (opened.offered !== undefined) {
              addAsPlainDownloads(opened.offered);
            }
          }}
        />
      )}

      <section
        aria-labelledby={itemId}
        className="mt-3 rounded border border-line p-3 [overflow-wrap:anywhere]"
      >
        <h3 id={itemId} className="font-semibold">
          {playlist === undefined ? words.item.heading : words.playlist.heading}
        </h3>
        <div role="status" className="mt-1">
          <WhatThePageHolds looked={looked} onOpenMediaPage={openMediaPage} />
        </div>
        {playlist !== undefined && (
          <div className="mt-3 flex flex-wrap items-center gap-2">
            <button
              type="button"
              className={BUTTON}
              disabled={importing.busy}
              onClick={importThePlaylist}
            >
              {importing.busy ? words.playlist.importing : words.playlist.import}
            </button>
            {importing.problem !== null && (
              <>
                <p role="alert" className="text-danger [overflow-wrap:anywhere]">
                  {importing.problem}
                </p>
                <button type="button" className={BUTTON} onClick={openPlaylistsPage}>
                  {words.playlist.openPlaylists}
                </button>
              </>
            )}
          </div>
        )}
      </section>

      {item !== undefined && (
        <>
          <Formats
            headingId={formatsId}
            item={item}
            chosen={format}
            onChoose={setFormat}
            audioOnly={audioOnly}
            onAudioOnly={setAudioOnly}
          />
          <SortingFields
            queues={queues}
            categories={categories}
            queue={queue}
            onQueue={setQueue}
            category={category}
            onCategory={setCategory}
            proposed={proposed}
          />
          <FolderField
            value={folder}
            onChange={(next) => {
              setFolder(next);
              setFolderTouched(true);
              setFolderProblem(null);
            }}
            shown={shown}
            ofCategory={folderOfCategory}
            remember={remember}
            onRemember={setRemember}
            problem={folderProblem}
            pickFolder={pickFolder}
          />
        </>
      )}

      {notAdded !== null && (
        <p role="alert" className="mt-4 text-danger [overflow-wrap:anywhere]">
          {notAdded}
        </p>
      )}

      <div className="mt-5 flex justify-end gap-2">
        <button type="button" className={BUTTON} onClick={onCancel}>
          {words.cancel}
        </button>
        {item !== undefined && (
          <button
            type="submit"
            className={`${BUTTON} font-semibold aria-disabled:opacity-60`}
            aria-disabled={sending ? true : undefined}
          >
            {sending ? words.adding : words.confirm}
          </button>
        )}
      </div>
    </form>
  );
}

/**
 * What a browser found on the page (subphase 8G): who offered the page, and the addresses of
 * its media elements, listed, with the one button that takes them to the dialog for many
 * addresses. Shown whatever the acknowledgement and the tools stand at: a plain download
 * needs neither.
 */
function Offered({
  headingId,
  offered,
  onAddPlain,
}: {
  headingId: string;
  offered: OfferedMedia;
  onAddPlain(): void;
}) {
  const count = offered.urls.length;
  const said = words.offered.by(offered.browser);
  return (
    <section
      aria-labelledby={headingId}
      className="mt-3 rounded border border-line p-3 [overflow-wrap:anywhere]"
    >
      <h3 id={headingId} className="font-semibold">
        {words.offered.heading}
      </h3>
      <p className="mt-1">{said}</p>
      {count === 0 ? (
        <p className="mt-1 text-content-muted">{words.offered.none}</p>
      ) : (
        <>
          <p className="mt-1">
            {count === 1 ? words.offered.address : words.offered.addresses(formatCount(count))}
          </p>
          <ul
            aria-label={words.offered.list}
            className="mt-1 max-h-40 list-disc overflow-auto pl-5 text-sm"
          >
            {offered.urls.map((url) => (
              <li key={url}>{url}</li>
            ))}
          </ul>
          <button type="button" className={`${BUTTON} mt-2`} onClick={onAddPlain}>
            {count === 1 ? words.offered.addOnePlain : words.offered.addPlain(formatCount(count))}
          </button>
        </>
      )}
    </section>
  );
}

/** What is said of the page: that it is being looked up, what it holds, or why it was not. */
function WhatThePageHolds({
  looked,
  onOpenMediaPage,
}: {
  looked: Looked;
  onOpenMediaPage(): void;
}) {
  switch (looked.phase) {
    case "not_asked":
      return <p className="text-content-muted">{words.item.notAsked}</p>;
    case "asking":
      return <p className="text-content-muted">{words.probing}</p>;
    case "refused":
      if (looked.code === "tool_missing") {
        return (
          <div>
            <p>{words.toolMissing(looked.reason)}</p>
            <button type="button" className={`${BUTTON} mt-2`} onClick={onOpenMediaPage}>
              {words.openMediaPage}
            </button>
          </div>
        );
      }
      if (looked.code === "not_acknowledged") {
        return <p>{words.notAcknowledged}</p>;
      }
      return <p>{words.notProbed(looked.reason)}</p>;
    case "said":
      return looked.said.kind === "playlist" ? (
        <Playlist playlist={looked.said.playlist} />
      ) : (
        <Item item={looked.said.item} />
      );
  }
}

function Item({ item }: { item: MediaItem | undefined }) {
  if (item === undefined) {
    return <p className="text-content-muted">{words.item.notKnown}</p>;
  }
  const rows: [string, string][] = [
    [words.item.title, titleOf(item)],
    [words.item.creator, item.creator ?? words.item.notKnown],
    [
      words.item.duration,
      item.duration === undefined ? words.item.notKnown : formatSeconds(item.duration),
    ],
    [words.item.kind, words.item.kinds[item.kind]],
  ];
  return (
    <div>
      <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1">
        {rows.map(([name, value]) => (
          <div key={name} className="contents">
            <dt className="text-content-muted">{name}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
      <p className="mt-2 text-xs text-content-muted">
        {[
          item.extractor === undefined ? null : words.item.source(item.extractor),
          item.chapters > 0 ? words.item.chapters(formatCount(item.chapters)) : null,
          item.has_thumbnail ? words.item.thumbnailLater : null,
        ]
          .filter((note) => note !== null)
          .join(" ")}
      </p>
    </div>
  );
}

function Playlist({ playlist }: { playlist: PlaylistPreview | undefined }) {
  const count = playlist?.count;
  const said =
    count === undefined
      ? words.playlist.countNotKnown
      : playlist?.title === undefined
        ? words.playlist.untitled(formatCount(count))
        : words.playlist.of(playlist.title, formatCount(count));
  return (
    <div>
      <p>{said}</p>
      <p className="mt-1 text-xs text-content-muted">{words.playlist.importNote}</p>
    </div>
  );
}

/** The formats as a table, each to be chosen by its radio button, a pair among them (Phase 9, subphase 9C). */
function Formats({
  headingId,
  item,
  chosen,
  onChoose,
  audioOnly,
  onAudioOnly,
}: {
  headingId: string;
  item: MediaItem;
  chosen: string | null;
  onChoose(format: string | null): void;
  audioOnly: boolean;
  onAudioOnly(audioOnly: boolean): void;
}) {
  const name = useId();
  const canQueue = queueable(item.formats);
  const columns = words.formats.columns;
  return (
    <section aria-labelledby={headingId} className="mt-4">
      <h3 id={headingId} className="font-semibold">
        {words.formats.heading}
      </h3>
      {item.formats.length === 0 ? (
        <p className="mt-1 text-content-muted">{words.formats.none}</p>
      ) : (
        <table className="mt-2 w-full text-sm" aria-label={words.formats.choose}>
          <thead>
            <tr className="text-left text-content-muted">
              <th scope="col" className="px-1 py-1">
                {columns.format}
              </th>
              <th scope="col" className="px-1 py-1">
                {columns.resolution}
              </th>
              <th scope="col" className="px-1 py-1">
                {columns.container}
              </th>
              <th scope="col" className="px-1 py-1">
                {columns.codecs}
              </th>
              <th scope="col" className="px-1 py-1 text-right">
                {columns.size}
              </th>
              <th scope="col" className="px-1 py-1">
                {columns.transfer}
              </th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td className="px-1 py-1" colSpan={6}>
                <label className="flex items-center gap-2">
                  <input
                    type="radio"
                    name={name}
                    checked={chosen === null}
                    onChange={() => {
                      onChoose(null);
                    }}
                  />
                  {words.formats.best}
                </label>
              </td>
            </tr>
            {item.formats.map((format) => (
              <FormatRow
                key={format.id}
                format={format}
                name={name}
                chosen={chosen === format.id}
                queueable={canQueue.includes(format)}
                onChoose={() => {
                  onChoose(format.id);
                }}
              />
            ))}
          </tbody>
        </table>
      )}
      <label className="mt-2 flex items-center gap-2">
        <input
          type="checkbox"
          checked={audioOnly}
          onChange={(event) => {
            onAudioOnly(event.target.checked);
          }}
        />
        {words.formats.audioOnly}
      </label>
    </section>
  );
}

function FormatRow({
  format,
  name,
  chosen,
  queueable: canQueue,
  onChoose,
}: {
  format: MediaFormat;
  name: string;
  chosen: boolean;
  queueable: boolean;
  onChoose(): void;
}) {
  const codecs = [format.video_codec, format.audio_codec].filter((codec) => codec !== undefined);
  const size =
    format.size === undefined
      ? ""
      : format.size_is_estimate
        ? words.formats.about(formatBytes(format.size))
        : formatBytes(format.size);
  const label = `${format.id} (${words.formats.shapes[format.shape]}${format.note === undefined ? "" : `, ${format.note}`})`;
  return (
    <tr className={canQueue ? undefined : "text-content-muted"}>
      <td className="px-1 py-1">
        <label className="flex items-center gap-2">
          <input
            type="radio"
            name={name}
            checked={chosen}
            disabled={!canQueue}
            aria-label={label}
            title={canQueue ? undefined : words.formats.cannotBeQueued}
            onChange={onChoose}
          />
          <span>{label}</span>
        </label>
      </td>
      <td className="px-1 py-1">{format.resolution ?? ""}</td>
      <td className="px-1 py-1">{format.container ?? ""}</td>
      <td className="px-1 py-1">{codecs.join(", ")}</td>
      <td className="px-1 py-1 text-right tabular-nums">{size}</td>
      <td className="px-1 py-1">{words.formats.transfers[format.transfer]}</td>
    </tr>
  );
}
