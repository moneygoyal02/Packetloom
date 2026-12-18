import type { DownloadSummary, EngineInfo, ProbeResult, Settings } from "@dlm/protocol";
import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { useStore } from "zustand";

import type { EngineConnection } from "../bridge/engine";
import {
  addOne,
  folderShown,
  NO_OPTIONS,
  optionsOf,
  probe,
  type OptionValues,
} from "../state/adding";
import type { DownloadsData } from "../state/downloadsData";
import { formatBytes, formatCount, formatMoment } from "../state/format";
import { nameOf } from "../state/names";
import { strings } from "../strings";
import { FolderField } from "./FolderField";
import { OptionsFields } from "./OptionsFields";
import { SortingFields } from "./SortingFields";

/** What the dialog for one address is opened with. */
export interface OneAddress {
  /** The address the field begins with: what a paste or a drop held. None: the user gives it. */
  readonly address: string;
  /** What there is to say of what was handed over: that it held no address. */
  readonly note: string | null;
}

/** What the dialogs that add need of the page around them. */
export interface AddingContext {
  connection: EngineConnection;
  /** The settings as the engine last told them, and what it says of itself. */
  settings: Settings | null;
  info: EngineInfo | null;
  /** Has the user choose a folder in the system's own dialog. */
  pickFolder(title: string, startIn?: string): Promise<string | null>;
  /** Makes a folder the one of the settings. Rejects with the engine's reason where it refuses. */
  rememberFolder(folder: string): Promise<void>;
  /** The queues and the categories, as the page holds them (Phase 6, subphase 6F). */
  records: Pick<DownloadsData, "queues" | "categories">;
}

export interface AddDialogProps extends AddingContext {
  /** What the dialog is opened with. `null`: it is closed. */
  opened: OneAddress | null;
  /** The download was put on record. */
  onAdded(row: DownloadSummary): void;
  /** The user asks to see the download that already has the address. */
  onShow(row: DownloadSummary): void;
  onClose(): void;
}

const FIELD = "w-full rounded border border-line bg-surface px-2 py-1";
const BUTTON = "rounded border border-line px-3 py-1";

function reasonOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * The dialog that adds one download (docs/phase-5b-plan.md, section 4.5).
 *
 * **Nothing is added until the user says so,** however the dialog was opened: by its button,
 * by a paste into the window, or by a drop on it. The engine is asked what the server says of
 * the file when an address is pasted into the field or the field is left, and not while the
 * address is being typed; what the server says is shown, and what it does not say is shown as
 * not known. The folder is in sight, and is named in the request.
 *
 * The dialog is made anew each time it opens: what was typed into it the time before, a user
 * and a password among it, is held nowhere.
 */
export function AddDialog({ opened, onClose, ...form }: AddDialogProps) {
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
      className="m-auto max-h-[94vh] w-[38rem] max-w-[94vw] overflow-auto rounded border border-line bg-surface p-5 text-content"
    >
      {opened !== null && (
        <AddForm
          {...form}
          opened={opened}
          titleId={titleId}
          onCancel={() => dialog.current?.close()}
        />
      )}
    </dialog>
  );
}

/** What is known of what the server says about the address in the field. */
type Asked =
  | { readonly phase: "not_asked" }
  | { readonly phase: "asking"; readonly of: string }
  | { readonly phase: "said"; readonly of: string; readonly said: ProbeResult }
  | { readonly phase: "not_said"; readonly of: string; readonly reason: string };

/** What is wrong with what the dialog holds, field by field, where the page can tell. */
interface Problems {
  readonly address: string | null;
  readonly folder: string | null;
  readonly options: string | null;
}

const NO_PROBLEMS: Problems = { address: null, folder: null, options: null };

/** The download that already has the address: its number, and its row once it was read. */
interface OnRecord {
  readonly id: number;
  readonly row: DownloadSummary | null;
  /** Why the row could not be read. `null`: it was, or is being read. */
  readonly notRead: string | null;
}

interface AddFormProps extends AddingContext {
  opened: OneAddress;
  titleId: string;
  onAdded(row: DownloadSummary): void;
  onShow(row: DownloadSummary): void;
  onCancel(): void;
}

function AddForm({
  opened,
  titleId,
  connection,
  settings,
  info,
  pickFolder,
  rememberFolder,
  records,
  onAdded,
  onShow,
  onCancel,
}: AddFormProps) {
  // The folder the dialog opened with. The settings may change while it is open; the field
  // holds what the user saw and left there.
  const [shown] = useState(() => folderShown(settings, info));
  const [address, setAddress] = useState(opened.address);
  const [asked, setAsked] = useState<Asked>({ phase: "not_asked" });
  const [folder, setFolder] = useState(shown.folder);
  /** The user typed or chose a folder: no category puts its own into the field any more. */
  const [folderTouched, setFolderTouched] = useState(false);
  const [remember, setRemember] = useState(false);
  const queues = useStore(records.queues.state);
  const categories = useStore(records.categories.state);
  const [queue, setQueue] = useState<number | null>(null);
  const [category, setCategory] = useState<number | null>(null);
  const servesLimits = info?.capabilities.includes("limits") === true;
  const [values, setValues] = useState<OptionValues>(NO_OPTIONS);
  const [problems, setProblems] = useState<Problems>(NO_PROBLEMS);
  const [sending, setSending] = useState(false);
  const [notAdded, setNotAdded] = useState<string | null>(null);
  const [onRecord, setOnRecord] = useState<OnRecord | null>(null);
  const addressField = useRef<HTMLInputElement>(null);
  /** The answer that changes nothing, where the user is asked about an address on record. */
  const leave = useRef<HTMLButtonElement>(null);
  const user = useRef<HTMLInputElement>(null);
  const password = useRef<HTMLInputElement>(null);
  /** Counts the questions to servers, so that an answer for an earlier address is dropped. */
  const question = useRef(0);
  /** The address was pasted into its field: the change that follows is asked about at once. */
  const pasted = useRef(false);
  /** Whether the dialog is still there: an answer that comes after it has closed is dropped. */
  const here = useRef(true);
  const addressId = useId();
  const addressNoteId = useId();
  const serverId = useId();

  // The category the download would be sorted into: the one that is chosen, else the one the
  // engine proposes for the address. Where it has a folder of its own, that folder is shown in
  // the field, and named in the request, until the user puts another there: the request names
  // the folder the dialog showed, and the category's folder is the one it proposes
  // (docs/phase-6-plan.md, section 4.6).
  const proposed = asked.phase === "said" ? (asked.said.category ?? null) : undefined;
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

  /** Asks the engine what the server says of an address, unless that is known or being asked. */
  const ask = (text: string) => {
    const url = text.trim();
    if (url === "") {
      return;
    }
    if ((asked.phase === "asking" || asked.phase === "said") && asked.of === url) {
      return;
    }
    question.current += 1;
    const mine = question.current;
    setAsked({ phase: "asking", of: url });
    void probe(connection, url).then((outcome) => {
      if (!here.current || question.current !== mine) {
        return;
      }
      setAsked(
        outcome.kind === "said"
          ? { phase: "said", of: url, said: outcome.said }
          : { phase: "not_said", of: url, reason: outcome.message },
      );
    });
  };

  // The keys begin in the address. An address the dialog was opened with was pasted or dropped:
  // the server is asked about it at once.
  const begin = useRef(() => {
    addressField.current?.focus();
    ask(opened.address);
  });
  useEffect(() => {
    here.current = true;
    begin.current();
    return () => {
      here.current = false;
    };
  }, []);

  // Asked about an address that is on record, the keys begin on the answer that changes
  // nothing: the fields they were in take no keys while the question stands.
  const asksAboutOneOnRecord = onRecord !== null;
  useEffect(() => {
    if (asksAboutOneOnRecord) {
      leave.current?.focus();
    }
  }, [asksAboutOneOnRecord]);

  const changeAddress = (text: string) => {
    setAddress(text);
    setProblems((before) => ({ ...before, address: null }));
    if (asked.phase !== "not_asked" && asked.of !== text.trim()) {
      // What the server said, it said of another address.
      question.current += 1;
      setAsked({ phase: "not_asked" });
    }
    if (pasted.current) {
      pasted.current = false;
      ask(text);
    }
  };

  const submit = async (again: boolean) => {
    if (sending) {
      return;
    }
    const url = address.trim();
    const into = folder.trim();
    const read = optionsOf({
      folder: into,
      values,
      user: user.current?.value ?? "",
      password: password.current?.value ?? "",
      again,
      queue,
      category,
    });
    const found: Problems = {
      address: url === "" ? strings.add.addressMissing : null,
      folder: into === "" ? strings.folder.missing : null,
      options: "problem" in read ? read.problem : null,
    };
    setProblems(found);
    setNotAdded(null);
    if (found.address !== null) {
      addressField.current?.focus();
    }
    if (!("options" in read) || found.address !== null || found.folder !== null) {
      return;
    }
    setSending(true);
    try {
      if (remember && !(shown.source === "setting" && shown.folder === into)) {
        try {
          await rememberFolder(into);
        } catch (error) {
          if (here.current) {
            setProblems({
              ...NO_PROBLEMS,
              folder: strings.folder.notRemembered(reasonOf(error)),
            });
          }
          return;
        }
      }
      const outcome = await addOne(connection, url, read.options);
      if (!here.current) {
        return;
      }
      switch (outcome.kind) {
        case "added":
          onAdded(outcome.row);
          break;
        case "on_record":
          setOnRecord({ id: outcome.id, row: null, notRead: null });
          void connection.call("downloads.get", { id: outcome.id }).then(
            (detail) => {
              if (here.current) {
                setOnRecord({ id: outcome.id, row: detail.download, notRead: null });
              }
            },
            (error: unknown) => {
              if (here.current) {
                setOnRecord({ id: outcome.id, row: null, notRead: reasonOf(error) });
              }
            },
          );
          break;
        case "refused":
          setOnRecord(null);
          setNotAdded(strings.add.notAdded(outcome.message));
          break;
      }
    } finally {
      if (here.current) {
        setSending(false);
      }
    }
  };

  const onSubmit = (event: FormEvent) => {
    event.preventDefault();
    if (onRecord === null) {
      void submit(false);
    }
  };

  return (
    <form noValidate autoComplete="off" onSubmit={onSubmit}>
      <h2 id={titleId} className="text-lg font-semibold">
        {strings.add.title}
      </h2>
      {opened.note !== null && <p className="mt-2 text-content-muted">{opened.note}</p>}

      {/* While the user is asked about an address that is on record, the fields make room
          for the question and stay as they are: the answer is for what they hold. */}
      <fieldset disabled={onRecord !== null} hidden={onRecord !== null} className="min-w-0">
        <div className="mt-4">
          <label htmlFor={addressId} className="mb-1 block text-content-muted">
            {strings.add.address}
          </label>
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
            aria-invalid={problems.address === null ? undefined : true}
            onChange={(event) => {
              changeAddress(event.target.value);
            }}
            onPaste={() => {
              pasted.current = true;
            }}
            onBlur={(event) => {
              const leftFor = event.relatedTarget as Element | null;
              // The window lost the keys, and the field has them again when the window is
              // back: nobody has left the field, and the address may be half typed.
              if (leftFor === null && !document.hasFocus()) {
                return;
              }
              // Left for one of the two answers of the dialog, the field is left for good:
              // what the server says would be shown to nobody.
              if (leftFor?.closest("[data-answer]") == null) {
                ask(address);
              }
            }}
          />
          <p id={addressNoteId} className="mt-1 text-xs text-content-muted">
            {strings.add.addressNote}
          </p>
          {problems.address !== null && (
            <p role="alert" className="mt-1 text-danger">
              {problems.address}
            </p>
          )}
        </div>

        <section
          aria-labelledby={serverId}
          className="mt-3 rounded border border-line p-3 [overflow-wrap:anywhere]"
        >
          <h3 id={serverId} className="font-semibold">
            {strings.add.server.heading}
          </h3>
          <div role="status" className="mt-1">
            <WhatTheServerSays asked={asked} />
          </div>
        </section>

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
            setProblems((before) => ({ ...before, folder: null }));
          }}
          shown={shown}
          ofCategory={folderOfCategory}
          remember={remember}
          onRemember={setRemember}
          problem={problems.folder}
          pickFolder={pickFolder}
        />

        <OptionsFields
          values={values}
          onChange={(change) => {
            setValues((before) => ({ ...before, ...change }));
            setProblems((before) => ({ ...before, options: null }));
          }}
          forOne
          user={user}
          password={password}
          problem={problems.options}
          servesLimits={servesLimits}
          fetchChecksum={(url) =>
            connection.call("downloads.fetch_checksum", { url }).then((result) => result.text)
          }
        />
      </fieldset>

      {notAdded !== null && (
        <p role="alert" className="mt-4 text-danger [overflow-wrap:anywhere]">
          {notAdded}
        </p>
      )}

      {onRecord === null ? (
        <div className="mt-5 flex justify-end gap-2">
          <button type="button" data-answer="no" className={BUTTON} onClick={onCancel}>
            {strings.add.cancel}
          </button>
          <button
            type="submit"
            data-answer="yes"
            className={`${BUTTON} font-semibold aria-disabled:opacity-60`}
            aria-disabled={sending ? true : undefined}
          >
            {sending ? strings.add.adding : strings.add.confirm}
          </button>
        </div>
      ) : (
        <div className="mt-4">
          <div role="alert">
            <p className="font-semibold">{strings.add.onRecord.heading}</p>
            <p className="mt-2 text-content-muted [overflow-wrap:anywhere]">{address.trim()}</p>
            <p className="mt-2 [overflow-wrap:anywhere]">{whereItIs(onRecord)}</p>
          </div>
          <div className="mt-5 flex flex-wrap justify-end gap-2">
            <button
              ref={leave}
              type="button"
              data-answer="no"
              className={BUTTON}
              onClick={onCancel}
            >
              {strings.add.cancel}
            </button>
            <button
              type="button"
              className={`${BUTTON} aria-disabled:opacity-60`}
              aria-disabled={sending ? true : undefined}
              onClick={() => {
                void submit(true);
              }}
            >
              {strings.add.onRecord.again}
            </button>
            {onRecord.row !== null && (
              <button
                type="button"
                className={`${BUTTON} font-semibold`}
                onClick={() => {
                  if (onRecord.row !== null) {
                    onShow(onRecord.row);
                  }
                }}
              >
                {strings.add.onRecord.show}
              </button>
            )}
          </div>
        </div>
      )}
    </form>
  );
}

/** What is said of the download that already has the address. */
function whereItIs(onRecord: OnRecord): string {
  if (onRecord.row !== null) {
    return strings.add.onRecord.as(
      nameOf(onRecord.row),
      strings.list.states[onRecord.row.state],
      formatMoment(onRecord.row.added_at),
    );
  }
  return onRecord.notRead === null
    ? strings.add.onRecord.reading
    : strings.add.onRecord.asNumber(formatCount(onRecord.id), onRecord.notRead);
}

/** Whether the file can be had in parts, as far as the server has shown or said. */
function partsOf(said: ProbeResult): string {
  switch (said.range_support) {
    case "yes":
      return strings.add.server.partsYes;
    case "no":
      return strings.add.server.partsNo;
    case "unknown":
      return said.claims_ranges ? strings.add.server.partsClaimed : strings.add.server.notKnown;
  }
}

function WhatTheServerSays({ asked }: { asked: Asked }) {
  switch (asked.phase) {
    case "not_asked":
      return <p className="text-content-muted">{strings.add.server.notAsked}</p>;
    case "asking":
      return <p className="text-content-muted">{strings.add.server.asking}</p>;
    case "not_said":
      return <p>{strings.add.server.notSaid(asked.reason)}</p>;
    case "said": {
      const { said } = asked;
      const { server } = strings.add;
      return (
        <>
          <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-0.5">
            <dt className="text-content-muted">{server.name}</dt>
            <dd>{said.file_name}</dd>
            <dt className="text-content-muted">{server.size}</dt>
            <dd>
              {said.total_size === undefined ? server.notKnown : formatBytes(said.total_size)}
            </dd>
            <dt className="text-content-muted">{server.type}</dt>
            <dd>{said.content_type ?? server.notKnown}</dd>
            <dt className="text-content-muted">{server.parts}</dt>
            <dd>{partsOf(said)}</dd>
            {said.redirects > 0 && (
              <>
                <dt className="text-content-muted">{server.redirects}</dt>
                <dd>{server.redirected(said.redirects, said.final_url)}</dd>
              </>
            )}
          </dl>
          {said.hides_an_executable && (
            <p className="mt-2 text-danger">{server.hidesAnExecutable}</p>
          )}
        </>
      );
    }
  }
}
