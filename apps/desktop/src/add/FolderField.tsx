import { useId, useState } from "react";

import type { FolderShown } from "../state/adding";
import { strings } from "../strings";

export interface FolderFieldProps {
  /** The folder the field holds. */
  value: string;
  onChange(folder: string): void;
  /** The folder the dialog opened with, and where it had it from. */
  shown: FolderShown;
  /**
   * The name of the category whose folder the field shows, where it shows one (Phase 6,
   * subphase 6F). `null`: the field shows no category's folder.
   */
  ofCategory?: string | null | undefined;
  /** Whether the folder is to be the one of the settings from now on. */
  remember: boolean;
  onRemember(remember: boolean): void;
  /** What is wrong with the folder, where the dialog or the engine found something. */
  problem: string | null;
  /** Has the user choose a folder in the system's own dialog. */
  pickFolder(title: string, startIn?: string): Promise<string | null>;
}

const FIELD = "min-w-0 flex-1 rounded border border-line bg-surface px-2 py-1";
const BUTTON = "shrink-0 whitespace-nowrap rounded border border-line px-3 py-1";

function reasonOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * The folder a download goes into, in the dialogs that add (docs/phase-5b-plan.md, section
 * 4.5). The field is in sight whenever something is added: nothing goes into a folder the user
 * has not seen. It begins with the folder the settings name; where they name none, with the
 * one the system names for downloads, and says that this one is a proposal. A folder that is
 * not the one of the settings can be made that, by a box of its own which nobody ticks but the
 * user. Another folder is typed, or chosen in the system's own dialog.
 */
export function FolderField({
  value,
  onChange,
  shown,
  ofCategory = null,
  remember,
  onRemember,
  problem,
  pickFolder,
}: FolderFieldProps) {
  const fieldId = useId();
  const noteId = useId();
  /** The system's dialog is open. */
  const [choosing, setChoosing] = useState(false);
  const [notChosen, setNotChosen] = useState<string | null>(null);
  const folder = value.trim();
  const isTheSetting = shown.source === "setting" && folder === shown.folder;
  const note =
    ofCategory !== null
      ? strings.sorting.folderOfCategory(ofCategory)
      : shown.source === "proposal" && folder === shown.folder
        ? strings.folder.proposal
        : folder === ""
          ? strings.folder.none
          : null;

  const choose = () => {
    if (choosing) {
      return;
    }
    setChoosing(true);
    setNotChosen(null);
    void pickFolder(strings.folder.chooseTitle, folder === "" ? undefined : folder)
      .then(
        (chosen) => {
          // A dialog that was closed without a choice changes nothing.
          if (chosen !== null) {
            onChange(chosen);
          }
        },
        (error: unknown) => {
          setNotChosen(strings.folder.notChosen(reasonOf(error)));
        },
      )
      .finally(() => {
        setChoosing(false);
      });
  };

  return (
    <div className="mt-4">
      <label htmlFor={fieldId} className="mb-1 block text-content-muted">
        {strings.folder.label}
      </label>
      <div className="flex gap-2">
        <input
          id={fieldId}
          type="text"
          className={FIELD}
          value={value}
          autoComplete="off"
          autoCapitalize="off"
          spellCheck={false}
          aria-describedby={note === null ? undefined : noteId}
          aria-invalid={problem === null ? undefined : true}
          onChange={(event) => {
            onChange(event.target.value);
          }}
        />
        <button
          type="button"
          className={BUTTON}
          aria-disabled={choosing ? true : undefined}
          onClick={choose}
        >
          {strings.folder.choose}
        </button>
      </div>
      {note !== null && (
        <p id={noteId} className="mt-1 text-xs text-content-muted">
          {note}
        </p>
      )}
      {folder !== "" && !isTheSetting && (
        <label className="mt-2 flex items-start gap-2">
          <input
            type="checkbox"
            className="mt-1"
            checked={remember}
            onChange={(event) => {
              onRemember(event.target.checked);
            }}
          />
          <span>{strings.folder.remember}</span>
        </label>
      )}
      {(problem ?? notChosen) !== null && (
        <p role="alert" className="mt-1 text-danger [overflow-wrap:anywhere]">
          {problem ?? notChosen}
        </p>
      )}
    </div>
  );
}
