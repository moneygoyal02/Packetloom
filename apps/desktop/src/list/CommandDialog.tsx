import { useEffect, useId, useRef, useState } from "react";

import { formatCount } from "../state/format";
import { nameOf } from "../state/names";
import { strings } from "../strings";
import { downloadsOf } from "./offers";
import type { Answer, Asked } from "./useCommands";

export interface CommandDialogProps {
  /** What the user is asked. `null`: nothing, and the dialog is closed. */
  asked: Asked | null;
  /**
   * The answer yes, with what the question asked beside it: what the box of a removal says,
   * `false` without one, and the queue that was chosen, where one was asked for.
   */
  onConfirm(answer: Answer): void;
  onCancel(): void;
}

/**
 * The question before a command that removes, or that is for everything that is listed
 * (docs/phase-5b-plan.md, section 4.4).
 *
 * **A removal asks one question with two separate answers:** whether the records go, which is
 * the button, and whether the files of completed downloads are deleted with them, which is a
 * box of its own. The box is empty every time the dialog opens: it is set by nobody but the
 * user, and what it was the last time is kept nowhere. A command for everything says first how
 * many downloads it is for.
 *
 * **"Move to queue…" asks which queue** (Phase 6, subphase 6F): the queues are offered as a
 * group of options, and the button moves the downloads to the one that is chosen. Nothing is
 * chosen until the user chooses.
 */
export function CommandDialog({ asked, onConfirm, onCancel }: CommandDialogProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const open = asked !== null;

  useEffect(() => {
    const element = dialog.current;
    if (element === null) {
      return;
    }
    if (open && !element.open) {
      element.showModal();
      // The keys begin on the answer that changes nothing.
      element.querySelector<HTMLButtonElement>("[data-answer=no]")?.focus();
    } else if (!open && element.open) {
      element.close();
    }
  }, [open]);

  return (
    <dialog
      ref={dialog}
      aria-labelledby={titleId}
      onClose={onCancel}
      className="m-auto w-[30rem] max-w-[90vw] rounded border border-line bg-surface p-5 text-content"
    >
      {/* The question is made anew each time it is asked, and its box with it. */}
      {asked !== null && (
        <Question
          asked={asked}
          titleId={titleId}
          onConfirm={onConfirm}
          onCancel={() => dialog.current?.close()}
        />
      )}
    </dialog>
  );
}

/** What a question says. */
interface Words {
  readonly title: string;
  readonly body: readonly string[];
  /** What the box says, where the question has one. */
  readonly box: string | null;
  /** What the button of the answer yes says. `null`: there is nothing to say yes to. */
  readonly yes: string | null;
  /** The answer yes takes something away for good. */
  readonly removes: boolean;
  /** The question asks for a queue, and the answer yes waits until one is chosen. */
  readonly asksForAQueue: boolean;
}

function filesOf(count: number): string {
  return strings.counted.files(count, formatCount(count));
}

/** The words of a removal of so many downloads, of which so many are complete. */
function removal(title: string, count: number, completed: number, deleteFiles: boolean): Words {
  const body = [strings.ask.removeRecords(count)];
  if (count > completed) {
    body.push(strings.ask.removeUnfinished);
  }
  return {
    title,
    body,
    box: completed > 0 ? strings.ask.deleteFiles(completed, formatCount(completed)) : null,
    yes:
      deleteFiles && completed > 0
        ? strings.ask.removeAndDeleteConfirm(downloadsOf(count), filesOf(completed))
        : strings.ask.removeConfirm(downloadsOf(count)),
    removes: true,
    asksForAQueue: false,
  };
}

function wordsOf(asked: Asked, deleteFiles: boolean): Words {
  const counting = (title: string): Words => ({
    title,
    body: [strings.ask.counting],
    box: null,
    yes: null,
    removes: false,
    asksForAQueue: false,
  });
  const nothing = (title: string, why: string): Words => ({
    title,
    body: [why],
    box: null,
    yes: null,
    removes: false,
    asksForAQueue: false,
  });
  switch (asked.kind) {
    case "everything": {
      const label = strings.commands.labels[asked.command];
      if (asked.count === null) {
        return counting(label);
      }
      if (asked.count === 0) {
        return nothing(label, strings.ask.everythingNone(label));
      }
      return {
        title: strings.ask.everythingTitle(label, downloadsOf(asked.count)),
        body: [strings.ask.everythingBody(label)],
        box: null,
        yes: strings.ask.everythingConfirm(label, downloadsOf(asked.count)),
        removes: false,
        asksForAQueue: false,
      };
    }
    case "remove": {
      const [only] = asked.rows;
      const completed = asked.rows.filter((row) => row.state === "completed").length;
      const title =
        asked.rows.length === 1 && only !== undefined
          ? strings.ask.removeTitleOne(nameOf(only))
          : strings.ask.removeTitle(downloadsOf(asked.rows.length));
      return removal(title, asked.rows.length, completed, deleteFiles);
    }
    case "remove_everything": {
      const label = strings.commands.labels.remove;
      if (asked.count === null || asked.completed === null) {
        return counting(label);
      }
      if (asked.count === 0) {
        return nothing(label, strings.ask.removeNone);
      }
      return removal(
        strings.ask.removeTitle(downloadsOf(asked.count)),
        asked.count,
        asked.completed,
        deleteFiles,
      );
    }
    case "clear_completed": {
      const label = strings.commands.labels.clear_completed;
      if (asked.count === null) {
        return counting(label);
      }
      if (asked.count === 0) {
        return nothing(label, strings.commands.nothingCompleted);
      }
      return {
        title: strings.ask.clearTitle(downloadsOf(asked.count)),
        body: [strings.ask.clearBody],
        box: null,
        yes: strings.ask.clearConfirm(downloadsOf(asked.count)),
        removes: true,
        asksForAQueue: false,
      };
    }
    case "move_to_queue": {
      const [only] = asked.rows;
      return {
        title:
          asked.rows.length === 1 && only !== undefined
            ? strings.ask.moveTitleOne(nameOf(only))
            : strings.ask.moveTitle(downloadsOf(asked.rows.length)),
        body: [strings.ask.moveBody],
        box: null,
        yes: strings.ask.moveConfirm(downloadsOf(asked.rows.length)),
        removes: false,
        asksForAQueue: true,
      };
    }
  }
}

interface QuestionProps {
  asked: Asked;
  titleId: string;
  onConfirm(answer: Answer): void;
  onCancel(): void;
}

/** The queues a download can be moved to: every queue but the one all the downloads are in. */
function queuesToChoose(asked: Asked & { kind: "move_to_queue" }) {
  const [first] = asked.rows;
  const ofAll = first !== undefined && asked.rows.every((row) => row.queue === first.queue);
  return asked.queues.filter((queue) => !(ofAll && queue.id === first.queue));
}

function Question({ asked, titleId, onConfirm, onCancel }: QuestionProps) {
  // Whether the files of completed downloads go too. It begins as no, each time.
  const [deleteFiles, setDeleteFiles] = useState(false);
  // The queue that was chosen, where the question asks for one. Nobody chooses for the user.
  const [chosen, setChosen] = useState<number | null>(null);
  const words = wordsOf(asked, deleteFiles);
  const queues = asked.kind === "move_to_queue" ? queuesToChoose(asked) : [];
  const canAnswer = !words.asksForAQueue || chosen !== null;
  return (
    <>
      <h2 id={titleId} className="text-lg font-semibold [overflow-wrap:anywhere]">
        {words.title}
      </h2>
      <div className="mt-3 flex flex-col gap-2">
        {words.body.map((line) => (
          <p key={line}>{line}</p>
        ))}
      </div>
      {words.asksForAQueue && (
        <fieldset className="mt-3">
          <legend className="mb-1 font-semibold">{strings.ask.moveQueues}</legend>
          {queues.length === 0 && (
            <p className="text-content-muted">{strings.commands.oneQueueOnly}</p>
          )}
          {queues.map((queue) => (
            <label key={queue.id} className="flex items-center gap-2 py-0.5">
              <input
                type="radio"
                name="queue"
                value={String(queue.id)}
                checked={chosen === queue.id}
                onChange={() => {
                  setChosen(queue.id);
                }}
              />
              <span className="[overflow-wrap:anywhere]">{queue.name}</span>
              {!queue.running && (
                <>
                  {/* A space of its own, so that the name reads "Night idle" to whoever hears it. */}{" "}
                  <span className="text-xs text-content-muted">{strings.groups.idle}</span>
                </>
              )}
            </label>
          ))}
        </fieldset>
      )}
      {words.box !== null && (
        <div className="mt-4">
          <label className="flex items-start gap-2">
            <input
              type="checkbox"
              className="mt-1"
              checked={deleteFiles}
              onChange={(event) => {
                setDeleteFiles(event.target.checked);
              }}
            />
            <span>{words.box}</span>
          </label>
          <p className="mt-1 pl-6 text-xs text-content-muted">{strings.ask.deleteFilesNote}</p>
        </div>
      )}
      <div className="mt-5 flex justify-end gap-2">
        <button
          type="button"
          data-answer="no"
          className="rounded border border-line px-3 py-1"
          onClick={onCancel}
        >
          {words.yes === null ? strings.ask.close : strings.ask.cancel}
        </button>
        {words.yes !== null && (
          <button
            type="button"
            className={
              words.removes
                ? "rounded border border-danger px-3 py-1 text-danger aria-disabled:opacity-60"
                : "rounded border border-line px-3 py-1 font-semibold aria-disabled:opacity-60"
            }
            aria-disabled={canAnswer ? undefined : true}
            onClick={() => {
              if (!canAnswer) {
                return;
              }
              // A box that is not shown says nothing.
              onConfirm({ deleteFiles: words.box !== null && deleteFiles, queue: chosen });
            }}
          >
            {words.yes}
          </button>
        )}
      </div>
    </>
  );
}
