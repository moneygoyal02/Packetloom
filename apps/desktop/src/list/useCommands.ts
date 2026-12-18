import type { DownloadSummary, Queue } from "@dlm/protocol";
import { useMemo, useRef, useState } from "react";
import { useStore } from "zustand";

import type { Clipboard } from "../bridge/clipboard";
import type { Everything, Outcome } from "../state/commandRunner";
import type { StateCommand } from "../state/commands";
import type { DownloadsData } from "../state/downloadsData";
import { formatCount } from "../state/format";
import { nameOf } from "../state/names";
import { targetsOf } from "../state/selectionStore";
import { strings } from "../strings";
import {
  downloadsOf,
  isMove,
  isStateCommand,
  noticeOf,
  offersOf,
  saidOf,
  type Action,
  type Move,
  type Notice,
  type Offer,
} from "./offers";

/**
 * What the user is asked before a command is carried out: a command for everything that is
 * listed says first how many downloads it is for, and a removal asks whether files go with it.
 * A count that is `null` is being asked of the engine.
 */
export type Asked =
  | {
      readonly kind: "everything";
      readonly command: StateCommand;
      readonly of: Everything;
      readonly count: number | null;
    }
  | { readonly kind: "remove"; readonly rows: readonly DownloadSummary[] }
  | {
      readonly kind: "remove_everything";
      readonly of: Everything;
      readonly count: number | null;
      /** How many of them are complete: those whose files a removal can delete. */
      readonly completed: number | null;
    }
  | { readonly kind: "clear_completed"; readonly count: number | null }
  /** Which queue the downloads go to (Phase 6, subphase 6F). */
  | {
      readonly kind: "move_to_queue";
      readonly rows: readonly DownloadSummary[];
      /** The queues to choose among: every queue the engine lists. */
      readonly queues: readonly Queue[];
    };

/** The answer to a question: yes, with what the question asked beside it. */
export interface Answer {
  /** The word about the files, from the box of a removal. `false` without one. */
  readonly deleteFiles: boolean;
  /** The queue that was chosen, where the question asked for one. */
  readonly queue: number | null;
}

/** The completed downloads, all of them, whatever the list shows. */
const THE_COMPLETED: Everything = { group: "completed", text: "", queue: null, category: null };

/** The numbers the engine was asked for a question. */
interface Counted {
  readonly count: number;
  readonly completed?: number;
}

export interface CommandsOfTheList {
  /** Every command with whether it is offered, and why not where it is not. */
  readonly offers: { readonly [A in Action]: Offer };
  /**
   * What a button, a row of the menu or a key asks for. A command that is not offered says
   * why and does nothing; one for named downloads is sent at once; one that removes, or is
   * for everything that is listed, asks first.
   */
  run(action: Action): void;
  /** What the user is being asked, if anything. */
  readonly asked: Asked | null;
  /** The answer yes, with what the question asked beside it. */
  confirm(answer: Answer): void;
  cancel(): void;
  /** What there is to show of the last command, if it did not do all it was asked. */
  readonly notice: Notice | null;
  dismiss(): void;
  /** Shows a text in the place of that, and says it: why something could not be selected. */
  tell(text: string): void;
  /**
   * Moves a download to a place in the queue the list shows, counted from 0: what a drag of
   * its row asks for (Phase 6, subphase 6F). Nothing where no queue is shown.
   */
  moveTo(id: number, to: number): void;
}

/**
 * The commands of the list, for the toolbar, the menu of a row and the keys
 * (docs/phase-5b-plan.md, section 4.4). A command is for what is selected, and where nothing
 * is selected, for the download the keys are on.
 */
export function useCommands(downloads: DownloadsData, clipboard: Clipboard): CommandsOfTheList {
  const { list, counts, selection, commands, announcer, queues, moving } = downloads;
  const selected = useStore(selection.state);
  const busy = useStore(commands.state, (state) => state.busy !== null);
  const last = useStore(commands.state, (state) => state.last);
  const counted = useStore(counts.state, (state) => state.counts);
  const group = useStore(list.window, (state) => state.query.group);
  const text = useStore(list.window, (state) => state.query.text);
  const queue = useStore(list.window, (state) => state.query.queue);
  const category = useStore(list.window, (state) => state.query.category);
  const matching = useStore(list.window, (state) => state.matching);
  const theQueues = useStore(queues.state);
  const [asked, setAsked] = useState<Asked | null>(null);
  /** What the page itself has to say: that an address could not be copied, or a count not made. */
  const [own, setOwn] = useState<Notice | null>(null);
  /** A move is being carried out: no other command is begun meanwhile. */
  const [moving_, setMoving] = useState(false);
  /** Counts every question, so that a count that arrives for an earlier one is dropped. */
  const question = useRef(0);

  const targets = useMemo(() => targetsOf(selected), [selected]);
  const offers = useMemo(
    () =>
      offersOf({
        targets,
        busy: busy || moving_,
        counts: counted,
        listed: { group, text, queue, category },
        matching,
        queues: theQueues,
      }),
    [targets, busy, moving_, counted, group, text, queue, category, matching, theQueues],
  );
  const notice = useMemo(() => {
    if (own !== null) {
      return own;
    }
    return last === null
      ? null
      : noticeOf(last, (id) => selection.state.getState().rows.get(id) ?? list.rows.get(id));
  }, [own, last, selection, list]);

  const said = (outcome: Outcome | null) => {
    if (outcome !== null) {
      announcer.say(saidOf(outcome));
    }
  };

  /** Asks the engine for the numbers a question shows, and puts them into it when they come. */
  const count = (numbers: () => Promise<Counted>, label: string) => {
    question.current += 1;
    const mine = question.current;
    numbers().then(
      (found) => {
        if (question.current === mine) {
          setAsked((before) => (before === null ? before : ({ ...before, ...found } as Asked)));
        }
      },
      (error: unknown) => {
        if (question.current === mine) {
          setAsked(null);
          setOwn({
            heading: strings.commands.failed(
              label,
              error instanceof Error ? error.message : String(error),
            ),
            lines: [],
          });
        }
      },
    );
  };

  const run = (action: Action) => {
    const offer = offers[action];
    if (!offer.offered) {
      if (offer.why !== null) {
        announcer.say(offer.why);
      }
      return;
    }
    setOwn(null);
    commands.dismiss();
    const label = strings.commands.labels[action];
    const of: Everything = { group, text, queue, category };

    if (action === "move_to_queue") {
      if (targets.kind === "some") {
        setAsked({ kind: "move_to_queue", rows: targets.rows, queues: theQueues.rows });
      }
      return;
    }
    if (isMove(action)) {
      const [only] = targets.kind === "some" ? targets.rows : [];
      if (only !== undefined && queue !== null) {
        void move(action, only, queue);
      }
      return;
    }

    if (action === "clear_completed") {
      setAsked({ kind: "clear_completed", count: null });
      count(async () => ({ count: await commands.count("remove", THE_COMPLETED) }), label);
      return;
    }
    if (targets.kind === "none") {
      return;
    }
    if (action === "details") {
      if (targets.kind === "some" && targets.rows[0]) {
        downloads.detail.open(targets.rows[0].id);
      }
      return;
    }
    if (action === "copy") {
      if (targets.kind === "some") {
        const addresses = targets.rows.map((row) => row.url);
        clipboard.write(addresses.join("\n")).then(
          () => {
            const written = strings.counted.addresses(
              addresses.length,
              formatCount(addresses.length),
            );
            announcer.say(strings.commands.copied(written));
          },
          (error: unknown) => {
            const reason = error instanceof Error ? error.message : String(error);
            setOwn({ heading: strings.commands.notCopied(reason), lines: [] });
          },
        );
      }
      return;
    }
    if (action === "remove") {
      if (targets.kind === "some") {
        setAsked({ kind: "remove", rows: targets.rows });
      } else {
        setAsked({ kind: "remove_everything", of, count: null, completed: null });
        count(async () => {
          const [all, completed] = await Promise.all([
            commands.count("remove", of),
            commands.countCompleted(of),
          ]);
          return { count: all, completed };
        }, label);
      }
      return;
    }
    if (!isStateCommand(action)) {
      return;
    }
    if (targets.kind === "some") {
      void commands
        .forThese(
          action,
          targets.rows.map((row) => row.id),
        )
        .then(said);
    } else {
      setAsked({ kind: "everything", command: action, of, count: null });
      count(async () => ({ count: await commands.count(action, of) }), label);
    }
  };

  /** Moves one download within the queue the list shows, and says what became of it. */
  const move = async (action: Move, row: DownloadSummary, within: number) => {
    const position = row.queue_position ?? 0;
    const ofTheQueue = theQueues.rows.find((one) => one.id === within);
    const to = {
      move_up: Math.max(0, position - 1),
      move_down: position + 1,
      move_to_top: 0,
      // One beyond the last is the end.
      move_to_end: ofTheQueue === undefined ? Number.MAX_SAFE_INTEGER : ofTheQueue.counts.all,
    }[action];
    setMoving(true);
    try {
      await moving.moveWithin(within, row.id, to);
      const where = {
        move_up: strings.commands.movedUp,
        move_down: strings.commands.movedDown,
        move_to_top: strings.commands.movedToTop,
        move_to_end: strings.commands.movedToEnd,
      }[action];
      announcer.say(strings.commands.moved(nameOf(row), where));
    } catch (error) {
      setOwn({
        heading: strings.commands.notMoved(error instanceof Error ? error.message : String(error)),
        lines: [],
      });
    } finally {
      setMoving(false);
    }
  };

  /** Moves downloads to the queue that was chosen, and says what became of them. */
  const moveToQueue = async (rows: readonly DownloadSummary[], to: number) => {
    setMoving(true);
    try {
      const outcome = await moving.moveToQueue(
        rows.map((row) => row.id),
        to,
      );
      const name = theQueues.rows.find((one) => one.id === to)?.name ?? String(to);
      if (outcome.moved > 0) {
        announcer.say(strings.commands.movedToQueue(downloadsOf(outcome.moved), name));
      }
      if (outcome.refused.length > 0) {
        const label = strings.commands.labels.move_to_queue;
        setOwn({
          heading:
            outcome.moved === 0
              ? strings.commands.leftAll(label, downloadsOf(outcome.refused.length))
              : strings.commands.left(
                  label,
                  formatCount(outcome.refused.length),
                  downloadsOf(rows.length),
                ),
          lines: outcome.refused.map(({ id, error }) => {
            const row = rows.find((one) => one.id === id);
            return row === undefined
              ? error.message
              : strings.commands.leftBecause(nameOf(row), error.message);
          }),
        });
      }
    } finally {
      setMoving(false);
    }
  };

  const confirm = ({ deleteFiles, queue: chosen }: Answer) => {
    if (asked === null) {
      return;
    }
    question.current += 1;
    setAsked(null);
    /** A command for everything is over with what it was for: nothing stays selected as a whole. */
    const saidAndCleared = (outcome: Outcome | null) => {
      selection.clear();
      said(outcome);
    };
    switch (asked.kind) {
      case "everything":
        void commands.forEverything(asked.command, asked.of).then(saidAndCleared);
        break;
      case "remove":
        void commands
          .removeThese(
            asked.rows.map((row) => row.id),
            deleteFiles,
          )
          .then(said);
        break;
      case "remove_everything":
        void commands.removeEverything(asked.of, deleteFiles).then(saidAndCleared);
        break;
      case "clear_completed":
        // The files of the completed downloads stay, whatever was said: this dialog has no
        // box for them.
        void commands.removeEverything(THE_COMPLETED, false).then(said);
        break;
      case "move_to_queue":
        if (chosen !== null) {
          void moveToQueue(asked.rows, chosen);
        }
        break;
    }
  };

  const cancel = () => {
    question.current += 1;
    setAsked(null);
  };

  const dismiss = () => {
    setOwn(null);
    commands.dismiss();
  };

  const tell = (heading: string) => {
    setOwn({ heading, lines: [] });
  };

  const moveTo = (id: number, to: number) => {
    const row = list.rows.get(id);
    if (queue === null || row === undefined || moving_ || busy) {
      return;
    }
    setOwn(null);
    setMoving(true);
    moving.moveWithin(queue, id, to).then(
      () => {
        setMoving(false);
        announcer.say(strings.commands.moved(nameOf(row), strings.commands.movedToPlace(to + 1)));
      },
      (error: unknown) => {
        setMoving(false);
        setOwn({
          heading: strings.commands.notMoved(
            error instanceof Error ? error.message : String(error),
          ),
          lines: [],
        });
      },
    );
  };

  return { offers, run, asked, confirm, cancel, notice, dismiss, tell, moveTo };
}
