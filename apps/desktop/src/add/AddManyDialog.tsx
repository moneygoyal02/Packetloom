import type { DownloadSummary } from "@dlm/protocol";
import {
  useDeferredValue,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
  type FormEvent,
} from "react";
import { useStore } from "zustand";

import { textOfFiles } from "../bridge/handedOver";
import { MOST_ADDRESSES, readAddresses } from "../state/addresses";
import {
  addMany,
  checkMany,
  folderShown,
  NO_OPTIONS,
  optionsOf,
  type AddedMany,
  type CheckedAddress,
  type OptionValues,
} from "../state/adding";
import { formatCount } from "../state/format";
import { strings } from "../strings";
import type { AddingContext } from "./AddDialog";
import { FolderField } from "./FolderField";
import { OptionsFields } from "./OptionsFields";
import { SortingFields } from "./SortingFields";

/** What the dialog for many addresses is opened with. */
export interface ManyAddresses {
  /** The text the field begins with: the addresses a paste or a drop held. None: the user gives them. */
  readonly text: string;
  /** What there is to say of what was handed over: files that were not read, addresses left out. */
  readonly note: string | null;
}

export interface AddManyDialogProps extends AddingContext {
  /** What the dialog is opened with. `null`: it is closed. */
  opened: ManyAddresses | null;
  /** Downloads were put on record. The dialog may stay, to say what was not added. */
  onAdded(rows: readonly DownloadSummary[]): void;
  onClose(): void;
}

/** How high a row of the list of checked addresses is, in pixels: an address, and a line below it. */
export const CHECKED_ROW_HEIGHT = 44;

/** How high that list is, in pixels: six of its rows. */
export const CHECKED_LIST_HEIGHT = 6 * CHECKED_ROW_HEIGHT;

/** How many rows are in the document beyond those in sight, on each side. */
const ROWS_BESIDE = 4;

/** How many addresses that were not added are listed one by one. The others are counted. */
export const NOT_ADDED_LISTED = 50;

/** The kinds of file the file chooser shows first. Whatever is picked is read as text. */
const TEXT_FILES = ".txt,.text,.lst,.list,.urls,.csv,.md,text/plain";

const FIELD = "w-full rounded border border-line bg-surface px-2 py-1";
const BUTTON = "rounded border border-line px-3 py-1 aria-disabled:opacity-60";

function reasonOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function addressesOf(count: number): string {
  return strings.counted.addresses(count, formatCount(count));
}

function downloadsOf(count: number): string {
  return strings.counted.downloads(count, formatCount(count));
}

/**
 * The dialog that adds many downloads at once (docs/phase-5b-plan.md, section 4.5).
 *
 * A text is read for the `http` and `https` addresses in it: what the user pastes or types, and
 * the content of a text file picked in the WebView's own file chooser, which hands the page
 * that content and no path. **The addresses are checked first, and nothing is added by the
 * check:** the engine says of each whether it would take it and, if not, why, and asks no
 * server for it. What the user then leaves ticked is added, a thousand addresses in a request.
 */
export function AddManyDialog({ opened, onClose, ...form }: AddManyDialogProps) {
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
      className="m-auto max-h-[94vh] w-[42rem] max-w-[94vw] overflow-auto rounded border border-line bg-surface p-5 text-content"
    >
      {opened !== null && (
        <ManyForm
          {...form}
          opened={opened}
          titleId={titleId}
          onCancel={() => dialog.current?.close()}
        />
      )}
    </dialog>
  );
}

/** How far the dialog is. */
type Stage =
  /** The addresses are being given. */
  | { readonly at: "write" }
  | { readonly at: "checking" }
  /** The engine has said of each address whether it would take it. */
  | { readonly at: "checked"; readonly checked: readonly CheckedAddress[] }
  | {
      readonly at: "adding";
      readonly checked: readonly CheckedAddress[];
      /** How many addresses have been asked for, of how many. */
      readonly asked: number;
      readonly of: number;
    }
  /** Not everything that was ticked was added. */
  | { readonly at: "done"; readonly outcome: AddedMany };

interface ManyFormProps extends AddingContext {
  opened: ManyAddresses;
  titleId: string;
  onAdded(rows: readonly DownloadSummary[]): void;
  onCancel(): void;
}

function ManyForm({
  opened,
  titleId,
  connection,
  settings,
  info,
  pickFolder,
  rememberFolder,
  records,
  onAdded,
  onCancel,
}: ManyFormProps) {
  const [shown] = useState(() => folderShown(settings, info));
  const [text, setText] = useState(opened.text);
  const [fileNote, setFileNote] = useState<string | null>(null);
  const [folder, setFolder] = useState(shown.folder);
  /** The user typed or chose a folder: no category puts its own into the field any more. */
  const [folderTouched, setFolderTouched] = useState(false);
  const [remember, setRemember] = useState(false);
  const queues = useStore(records.queues.state);
  const categories = useStore(records.categories.state);
  const [queue, setQueue] = useState<number | null>(null);
  const [category, setCategory] = useState<number | null>(null);
  const servesLimits = info?.capabilities.includes("limits") === true;
  // A category that is chosen for all and has a folder of its own puts it into the field,
  // until the user puts another there (docs/phase-6-plan.md, section 4.6).
  const ofTheCategory =
    category === null ? undefined : categories.rows.find((one) => one.id === category);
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
  const [values, setValues] = useState<OptionValues>(NO_OPTIONS);
  const [stage, setStage] = useState<Stage>({ at: "write" });
  /** The places, in the list of what was checked, of the addresses that are to be added. */
  const [ticked, setTicked] = useState<ReadonlySet<number>>(new Set());
  const [problems, setProblems] = useState<{
    readonly text: string | null;
    readonly folder: string | null;
    readonly options: string | null;
  }>({ text: null, folder: null, options: null });
  const [failure, setFailure] = useState<string | null>(null);
  const textField = useRef<HTMLTextAreaElement>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const user = useRef<HTMLInputElement>(null);
  const password = useRef<HTMLInputElement>(null);
  const here = useRef(true);
  const textId = useId();
  const textNoteId = useId();
  // A long text is read for its addresses beside the typing, not before every key is shown.
  const settled = useDeferredValue(text);
  const read = useMemo(() => readAddresses(settled), [settled]);

  useEffect(() => {
    here.current = true;
    textField.current?.focus();
    return () => {
      here.current = false;
    };
  }, []);

  /** The options of the request, from what the fields hold, or `null` where something is wrong. */
  const options = () => {
    const into = folder.trim();
    const given = optionsOf({
      folder: into,
      values,
      user: user.current?.value ?? "",
      password: password.current?.value ?? "",
      again: false,
      queue,
      category,
    });
    // What is read now is what is checked: the text as it stands, not as it stood a moment ago.
    const addresses = readAddresses(text).addresses;
    setProblems({
      text: addresses.length === 0 ? strings.addMany.nothingRead : null,
      folder: into === "" ? strings.folder.missing : null,
      options: "problem" in given ? given.problem : null,
    });
    if (addresses.length === 0 || into === "" || !("options" in given)) {
      return null;
    }
    return { addresses, into, options: given.options };
  };

  const check = async () => {
    if (stage.at !== "write") {
      return;
    }
    setFailure(null);
    const asked = options();
    if (asked === null) {
      return;
    }
    setStage({ at: "checking" });
    try {
      const checked = await checkMany(connection, asked.addresses, asked.options);
      if (!here.current) {
        return;
      }
      setTicked(new Set(checked.flatMap((one, index) => (one.error === null ? [index] : []))));
      setStage({ at: "checked", checked });
    } catch (error) {
      if (here.current) {
        setFailure(strings.addMany.notChecked(reasonOf(error)));
        setStage({ at: "write" });
      }
    }
  };

  const add = async () => {
    if (stage.at !== "checked") {
      return;
    }
    const { checked } = stage;
    const urls = checked.flatMap((one, index) => (ticked.has(index) ? [one.url] : []));
    if (urls.length === 0) {
      setFailure(strings.addMany.nothingTicked);
      return;
    }
    // The fields are as they were when the addresses were checked: they cannot be reached
    // while the list of what was checked is shown.
    const asked = options();
    if (asked === null) {
      return;
    }
    setFailure(null);
    setStage({ at: "adding", checked, asked: 0, of: urls.length });
    if (remember && !(shown.source === "setting" && shown.folder === asked.into)) {
      try {
        await rememberFolder(asked.into);
      } catch (error) {
        if (here.current) {
          setFailure(strings.folder.notRemembered(reasonOf(error)));
          setStage({ at: "checked", checked });
        }
        return;
      }
    }
    const outcome = await addMany(connection, urls, asked.options, (done) => {
      if (here.current) {
        setStage({ at: "adding", checked, asked: done, of: urls.length });
      }
    });
    if (outcome.added.length > 0) {
      // Said also where the dialog has closed meanwhile: the downloads are on record.
      onAdded(outcome.added);
    }
    if (!here.current) {
      return;
    }
    if (outcome.refused.length === 0 && outcome.failure === null) {
      onCancel();
    } else {
      setStage({ at: "done", outcome });
    }
  };

  const onFile = (event: ChangeEvent<HTMLInputElement>) => {
    const input = event.currentTarget;
    const files = [...(input.files ?? [])];
    // Emptied, so that the same file can be picked again.
    input.value = "";
    void textOfFiles(files).then(({ text: content, notRead }) => {
      if (!here.current) {
        return;
      }
      const found = readAddresses(content).addresses;
      if (notRead.length > 0) {
        setFileNote(strings.addMany.fileNotRead(notRead.join(", ")));
      } else if (found.length === 0 && files.length > 0) {
        setFileNote(strings.addMany.nothingInFile(files.map((file) => file.name).join(", ")));
      } else {
        setFileNote(null);
      }
      if (found.length > 0) {
        // The addresses of the file are put behind what the field holds, each on a line.
        setText((before) => {
          const kept = before.trim() === "" ? "" : `${before.trimEnd()}\n`;
          return `${kept}${found.join("\n")}\n`;
        });
        setProblems((before) => ({ ...before, text: null }));
      }
    });
  };

  const onSubmit = (event: FormEvent) => {
    event.preventDefault();
    if (stage.at === "write") {
      void check();
    } else if (stage.at === "checked") {
      void add();
    }
  };

  const writing = stage.at === "write" || stage.at === "checking";
  const countLine =
    read.addresses.length === 0
      ? settled.trim() === ""
        ? ""
        : strings.addMany.nothingRead
      : [
          strings.addMany.read(addressesOf(read.addresses.length)),
          ...(read.repeated > 0 ? [strings.addMany.repeated(addressesOf(read.repeated))] : []),
          ...(read.beyond > 0
            ? [strings.addMany.beyond(addressesOf(read.beyond), formatCount(MOST_ADDRESSES))]
            : []),
        ].join(" ");

  return (
    <form noValidate autoComplete="off" onSubmit={onSubmit}>
      <h2 id={titleId} className="text-lg font-semibold">
        {strings.addMany.title}
      </h2>
      {opened.note !== null && writing && <p className="mt-2 text-content-muted">{opened.note}</p>}

      {/* The fields stay in the document while the list of what was checked is shown: what
          they hold is what the addresses were checked with, and are added with. */}
      <div hidden={!writing}>
        <div className="mt-4">
          <label htmlFor={textId} className="mb-1 block text-content-muted">
            {strings.addMany.text}
          </label>
          <textarea
            ref={textField}
            id={textId}
            rows={6}
            className={`${FIELD} font-mono text-xs`}
            value={text}
            autoComplete="off"
            autoCapitalize="off"
            spellCheck={false}
            aria-describedby={textNoteId}
            aria-invalid={problems.text === null ? undefined : true}
            onChange={(event) => {
              setText(event.target.value);
              setProblems((before) => ({ ...before, text: null }));
            }}
          />
          <p id={textNoteId} className="mt-1 text-xs text-content-muted">
            {strings.addMany.textNote}
          </p>
          <div className="mt-2 flex flex-wrap items-center gap-3">
            <button
              type="button"
              className={BUTTON}
              onClick={() => {
                fileInput.current?.click();
              }}
            >
              {strings.addMany.readFile}
            </button>
            <input
              ref={fileInput}
              type="file"
              hidden
              multiple
              accept={TEXT_FILES}
              aria-label={strings.addMany.readFile}
              onChange={onFile}
            />
            <p role="status" className="min-w-0 flex-1">
              {countLine}
            </p>
          </div>
          {fileNote !== null && (
            <p role="alert" className="mt-1 text-danger [overflow-wrap:anywhere]">
              {fileNote}
            </p>
          )}
          {problems.text !== null && (
            <p role="alert" className="mt-1 text-danger">
              {problems.text}
            </p>
          )}
        </div>

        <SortingFields
          queues={queues}
          categories={categories}
          queue={queue}
          onQueue={setQueue}
          category={category}
          onCategory={setCategory}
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
          forOne={false}
          user={user}
          password={password}
          problem={problems.options}
          servesLimits={servesLimits}
        />
      </div>

      {(stage.at === "checked" || stage.at === "adding") && (
        <WhatWasChecked
          checked={stage.checked}
          ticked={ticked}
          onTicked={stage.at === "checked" ? setTicked : null}
        />
      )}
      {stage.at === "adding" && (
        <p role="status" className="mt-3">
          {strings.addMany.adding(formatCount(stage.asked), formatCount(stage.of))}
        </p>
      )}
      {stage.at === "checking" && (
        <p role="status" className="mt-3">
          {strings.addMany.checking}
        </p>
      )}
      {stage.at === "done" && <WhatWasNotAdded outcome={stage.outcome} />}

      {failure !== null && (
        <p role="alert" className="mt-3 text-danger [overflow-wrap:anywhere]">
          {failure}
        </p>
      )}

      <div className="mt-5 flex flex-wrap justify-end gap-2">
        {stage.at === "done" ? (
          <button type="button" className={`${BUTTON} font-semibold`} onClick={onCancel}>
            {strings.addMany.close}
          </button>
        ) : (
          <>
            <button type="button" className={BUTTON} onClick={onCancel}>
              {strings.add.cancel}
            </button>
            {(stage.at === "checked" || stage.at === "adding") && (
              <button
                type="button"
                className={BUTTON}
                aria-disabled={stage.at === "adding" ? true : undefined}
                onClick={() => {
                  if (stage.at === "checked") {
                    setFailure(null);
                    setStage({ at: "write" });
                  }
                }}
              >
                {strings.addMany.back}
              </button>
            )}
            <button
              type="submit"
              className={`${BUTTON} font-semibold`}
              aria-disabled={stage.at === "checking" || stage.at === "adding" ? true : undefined}
            >
              {writing
                ? read.addresses.length === 0
                  ? strings.addMany.check
                  : strings.addMany.checkThese(addressesOf(read.addresses.length))
                : strings.addMany.add(downloadsOf(ticked.size))}
            </button>
          </>
        )}
      </div>
    </form>
  );
}

interface WhatWasCheckedProps {
  checked: readonly CheckedAddress[];
  ticked: ReadonlySet<number>;
  /** Takes the ticks as the user changes them. `null`: they cannot be changed any more. */
  onTicked: ((ticked: ReadonlySet<number>) => void) | null;
}

/**
 * Every address that was checked, with whether the engine would take it and, if not, why. An
 * address that would be taken is ticked, and stays ticked unless the user takes the tick away;
 * one that would not be taken cannot be ticked.
 *
 * A text can hold ten thousand addresses. The rows have one height, and the document holds
 * those in sight and a few beside them, as the list of the downloads does.
 */
function WhatWasChecked({ checked, ticked, onTicked }: WhatWasCheckedProps) {
  const [scrolled, setScrolled] = useState(0);
  const id = useId();
  const taken = checked.filter((one) => one.error === null).length;
  const first = Math.max(0, Math.floor(scrolled / CHECKED_ROW_HEIGHT) - ROWS_BESIDE);
  const last = Math.min(
    checked.length,
    Math.ceil((scrolled + CHECKED_LIST_HEIGHT) / CHECKED_ROW_HEIGHT) + ROWS_BESIDE,
  );

  return (
    <div className="mt-4">
      <p role="status">
        {taken === checked.length
          ? strings.addMany.allTaken(addressesOf(taken))
          : strings.addMany.checked(formatCount(taken), formatCount(checked.length - taken))}
      </p>
      <div
        className="mt-2 overflow-auto rounded border border-line"
        style={{ height: CHECKED_LIST_HEIGHT }}
        onScroll={(event) => {
          setScrolled(event.currentTarget.scrollTop);
        }}
      >
        <ul
          aria-label={strings.addMany.list}
          className="relative"
          style={{ height: checked.length * CHECKED_ROW_HEIGHT }}
        >
          {checked.slice(first, last).map((one, offset) => {
            const index = first + offset;
            const box = `${id}-${String(index)}`;
            return (
              <li
                key={index}
                aria-setsize={checked.length}
                aria-posinset={index + 1}
                className="absolute inset-x-0 flex items-start gap-2 border-b border-line px-2 py-1"
                style={{ top: index * CHECKED_ROW_HEIGHT, height: CHECKED_ROW_HEIGHT }}
              >
                <input
                  id={box}
                  type="checkbox"
                  className="mt-1 aria-disabled:opacity-60"
                  checked={ticked.has(index)}
                  aria-disabled={one.error !== null || onTicked === null ? true : undefined}
                  aria-describedby={`${box}-says`}
                  onChange={(event) => {
                    // An address the engine would not take stays without a tick.
                    if (one.error !== null || onTicked === null) {
                      return;
                    }
                    const next = new Set(ticked);
                    if (event.target.checked) {
                      next.add(index);
                    } else {
                      next.delete(index);
                    }
                    onTicked(next);
                  }}
                />
                <div className="min-w-0 flex-1">
                  <label htmlFor={box} className="block truncate" title={one.url}>
                    {one.url}
                  </label>
                  <p
                    id={`${box}-says`}
                    className={
                      one.error === null
                        ? "truncate text-xs text-content-muted"
                        : "truncate text-xs text-danger"
                    }
                    title={one.error?.message}
                  >
                    {one.error === null ? strings.addMany.wouldBeTaken : one.error.message}
                  </p>
                </div>
              </li>
            );
          })}
        </ul>
      </div>
      {onTicked !== null && (
        <div className="mt-2 flex flex-wrap gap-2">
          <button
            type="button"
            className={BUTTON}
            onClick={() => {
              onTicked(
                new Set(checked.flatMap((one, index) => (one.error === null ? [index] : []))),
              );
            }}
          >
            {strings.addMany.tickAll}
          </button>
          <button
            type="button"
            className={BUTTON}
            onClick={() => {
              onTicked(new Set());
            }}
          >
            {strings.addMany.untickAll}
          </button>
        </div>
      )}
    </div>
  );
}

/** What was added, and the addresses that were not, each with the reason. */
function WhatWasNotAdded({ outcome }: { outcome: AddedMany }) {
  const listed = outcome.refused.slice(0, NOT_ADDED_LISTED);
  const more = outcome.refused.length - listed.length;
  return (
    <div className="mt-4">
      <div role="alert">
        <p>
          {outcome.refused.length === 0
            ? strings.addMany.added(downloadsOf(outcome.added.length))
            : strings.addMany.notAllAdded(
                downloadsOf(outcome.added.length),
                addressesOf(outcome.refused.length),
              )}
        </p>
        {outcome.failure !== null && (
          <p className="mt-1 text-danger [overflow-wrap:anywhere]">
            {strings.addMany.stopped(outcome.failure, addressesOf(outcome.notAsked))}
          </p>
        )}
      </div>
      {listed.length > 0 && (
        <ul className="mt-2 list-disc pl-5">
          {listed.map((one) => (
            <li key={one.url} className="[overflow-wrap:anywhere]">
              {one.url}
              <span className="block text-xs text-danger">{one.error?.message}</span>
            </li>
          ))}
          {more > 0 && <li>{strings.commands.leftMore(addressesOf(more))}</li>}
        </ul>
      )}
    </div>
  );
}
