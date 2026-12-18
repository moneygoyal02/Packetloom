import {
  LIMITS,
  type CreateQueueParams,
  type Priority,
  type Queue,
  type UpdateQueueParams,
} from "@dlm/protocol";
import { useId, useState } from "react";

import type { EngineConnection } from "../bridge/engine";
import { formatCount } from "../state/format";
import type { RecordStore } from "../state/recordStore";
import { strings } from "../strings";
import { LimitInput, useLimitInput } from "./limitInput";
import { button, field, Field, Outcome, useSaving } from "./pages";
import { RecordsPage } from "./records";

const words = strings.settings.queues;
const shared = strings.settings.records;
const PRIORITIES: readonly Priority[] = ["low", "normal", "high"];

export interface QueuesPageProps {
  connection: EngineConnection;
  queues: RecordStore<Queue>;
  /** Whether the engine lists the capability `queues`. */
  served: boolean;
}

/**
 * The page of the queues (Phase 6, subphase 6F; docs/phase-6-plan.md, section 4.8): each queue
 * with its words and counts, its name, priority, ceiling and limit saved with its button,
 * enabled as a box, started and stopped with a button, and removed with where its downloads
 * go; and below them the form that adds one. Every value shown is one the engine confirmed:
 * the queues are those the page holds, kept right by the engine's events.
 */
export function QueuesPage({ connection, queues, served }: QueuesPageProps) {
  return (
    <RecordsPage
      label={strings.settings.pageNames.queues}
      served={served}
      notServed={words.notServed}
      intro={words.intro}
      store={queues}
      none={words.none}
      adding={<AddQueue connection={connection} />}
    >
      {(rows) =>
        rows.map((queue) => (
          <QueueForm key={queue.id} queue={queue} others={rows} connection={connection} />
        ))
      }
    </RecordsPage>
  );
}

/**
 * What is said of a queue: its word, running or idle, how many downloads it holds, and of
 * the default queue what it is. One text, so that a screen reader and a test read one
 * sentence, and not its pieces (`scripts/common.ps1`, `Get-GroupTexts`).
 */
function saidOf(queue: Queue): string {
  const counts = words.counts(
    formatCount(queue.counts.waiting),
    formatCount(queue.counts.active),
    formatCount(queue.counts.all),
  );
  const said = `${queue.running ? shared.running : shared.idle}. ${counts}.`;
  return queue.is_default ? `${said} ${words.defaultQueue}` : said;
}

function QueueForm({
  queue,
  others,
  connection,
}: {
  queue: Queue;
  others: readonly Queue[];
  connection: EngineConnection;
}) {
  const [name, setName] = useState(queue.name);
  const [priority, setPriority] = useState<Priority>(queue.priority);
  const [ceiling, setCeiling] = useState(String(queue.max_active));
  const limit = useLimitInput(queue.speed_limit);
  const [removing, setRemoving] = useState(false);
  const saving = useSaving((patch: UpdateQueueParams) => connection.call("queues.update", patch));
  const switching = useSaving((patch: UpdateQueueParams) =>
    connection.call("queues.update", patch),
  );
  const running = useSaving((start: boolean) =>
    connection.call(start ? "queues.start" : "queues.stop", { ids: [queue.id] }),
  );
  const headingId = useId();
  const nameId = useId();
  const ceilingId = useId();
  const ceilingNoteId = useId();

  const save = () => {
    const typed = name.trim();
    if (typed === "") {
      saving.refuse(shared.nameMissing);
      return;
    }
    const read = limit.read();
    if (read.kind === "wrong") {
      saving.refuse(strings.settings.limit.empty);
      return;
    }
    const patch: UpdateQueueParams = { id: queue.id };
    if (typed !== queue.name) {
      patch.name = typed;
    }
    if (priority !== queue.priority) {
      patch.priority = priority;
    }
    // What is not a whole number is sent as it stands, and the engine says why not.
    const ceilingNumber = Number(ceiling);
    if (ceilingNumber !== queue.max_active) {
      patch.max_active = ceilingNumber;
    }
    if (read.kind === "bytes" && read.bytes !== queue.speed_limit) {
      patch.speed_limit = read.bytes;
    } else if (read.kind === "none" && queue.speed_limit !== undefined) {
      patch.clear = ["speed_limit"];
    }
    saving.save(patch);
  };

  return (
    <fieldset
      aria-labelledby={headingId}
      className="flex flex-col gap-2 rounded border border-line p-3"
    >
      <legend id={headingId} className="px-1 font-semibold">
        {queue.name}
      </legend>
      <p className="text-content-muted">{saidOf(queue)}</p>
      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          className={button}
          disabled={running.busy}
          onClick={() => {
            running.save(!queue.running);
          }}
        >
          {queue.running ? words.stop : words.start}
        </button>
        <label className="flex items-center gap-2">
          <input
            type="checkbox"
            checked={queue.enabled}
            disabled={queue.is_default || switching.busy}
            onChange={(event) => {
              switching.save({ id: queue.id, enabled: event.target.checked });
            }}
          />
          {words.enabled}
        </label>
      </div>
      <p className="text-xs text-content-muted">{`${words.stopNote} ${words.enabledNote}`}</p>
      {(running.problem !== null || switching.problem !== null) && (
        <p role="alert" className="text-danger">
          {strings.settings.refused(running.problem ?? switching.problem ?? "")}
        </p>
      )}
      <div className="grid grid-cols-2 gap-3">
        <div className="flex flex-col gap-1">
          <label htmlFor={nameId}>{shared.name}</label>
          <input
            id={nameId}
            className={field}
            value={name}
            maxLength={64}
            spellCheck={false}
            onChange={(event) => {
              setName(event.target.value);
            }}
          />
        </div>
        <div className="flex flex-col gap-1">
          <label htmlFor={ceilingId}>{words.ceiling}</label>
          <input
            id={ceilingId}
            type="number"
            min={1}
            max={LIMITS.activeDownloads}
            className={field}
            value={ceiling}
            aria-describedby={ceilingNoteId}
            onChange={(event) => {
              setCeiling(event.target.value);
            }}
          />
          <p id={ceilingNoteId} className="text-xs text-content-muted">
            {words.ceilingNote(formatCount(LIMITS.activeDownloads))}
          </p>
        </div>
      </div>
      <fieldset>
        <legend className="mb-1">{words.priority}</legend>
        <div className="flex flex-wrap gap-4">
          {PRIORITIES.map((value) => (
            <label key={value} className="flex items-center gap-2">
              <input
                type="radio"
                name={`priority-${String(queue.id)}`}
                value={value}
                checked={priority === value}
                onChange={() => {
                  setPriority(value);
                }}
              />
              {words.priorities[value]}
            </label>
          ))}
        </div>
      </fieldset>
      <LimitInput label={words.limit} input={limit} note={words.limitNote} />
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          className={button}
          aria-label={words.save(queue.name)}
          disabled={saving.busy}
          onClick={save}
        >
          {strings.settings.save}
        </button>
        {!queue.is_default && (
          <button
            type="button"
            className={button}
            onClick={() => {
              setRemoving(true);
            }}
          >
            {shared.remove}
          </button>
        )}
      </div>
      <Outcome saving={saving} />
      {removing && (
        <RemoveQueue
          queue={queue}
          others={others.filter((other) => other.id !== queue.id)}
          connection={connection}
          onDone={() => {
            setRemoving(false);
          }}
        />
      )}
    </fieldset>
  );
}

/** The question before a queue is removed: where its downloads go, where it holds any. */
function RemoveQueue({
  queue,
  others,
  connection,
  onDone,
}: {
  queue: Queue;
  others: readonly Queue[];
  connection: EngineConnection;
  onDone(): void;
}) {
  const holds = queue.counts.all > 0;
  const [target, setTarget] = useState<number | null>(
    others.find((other) => other.is_default)?.id ?? null,
  );
  const removing = useSaving((params: { id: number; move_to?: number }) =>
    connection.call("queues.delete", params),
  );
  const selectId = useId();
  return (
    <div
      role="alertdialog"
      aria-label={words.removeTitle(queue.name)}
      className="rounded border border-danger p-3"
    >
      <p className="font-semibold">{words.removeTitle(queue.name)}</p>
      <p className="mt-1 text-content-muted">
        {holds
          ? words.removeHolds(
              strings.counted.downloads(queue.counts.all, formatCount(queue.counts.all)),
            )
          : words.removeEmpty}
      </p>
      {holds && (
        <div className="mt-2 flex flex-col gap-1">
          <label htmlFor={selectId}>{words.moveTo}</label>
          <select
            id={selectId}
            className={field}
            value={target === null ? "" : String(target)}
            onChange={(event) => {
              setTarget(event.target.value === "" ? null : Number(event.target.value));
            }}
          >
            {others.map((other) => (
              <option key={other.id} value={String(other.id)}>
                {other.name}
              </option>
            ))}
          </select>
        </div>
      )}
      <div className="mt-3 flex gap-2">
        <button type="button" className={button} onClick={onDone}>
          {shared.cancel}
        </button>
        <button
          type="button"
          className="rounded border border-danger px-3 py-1 text-danger disabled:opacity-50"
          disabled={removing.busy || (holds && target === null)}
          onClick={() => {
            removing.save(
              holds && target !== null ? { id: queue.id, move_to: target } : { id: queue.id },
              onDone,
            );
          }}
        >
          {removing.busy ? shared.removing : shared.remove}
        </button>
      </div>
      {removing.problem !== null && (
        <p role="alert" className="mt-1 text-danger">
          {shared.notRemoved(removing.problem)}
        </p>
      )}
    </div>
  );
}

/** The form that adds a queue: a name, and the rest as the engine has it until changed. */
function AddQueue({ connection }: { connection: EngineConnection }) {
  const [name, setName] = useState("");
  const [priority, setPriority] = useState<Priority>("normal");
  const adding = useSaving((params: CreateQueueParams) => connection.call("queues.create", params));
  const headingId = useId();
  return (
    <fieldset
      aria-labelledby={headingId}
      className="flex flex-col gap-2 rounded border border-line p-3"
    >
      <legend id={headingId} className="px-1 font-semibold">
        {words.addHeading}
      </legend>
      <p className="text-xs text-content-muted">{words.addNote}</p>
      <Field label={shared.name}>
        {(id) => (
          <input
            id={id}
            className={field}
            value={name}
            maxLength={64}
            spellCheck={false}
            onChange={(event) => {
              setName(event.target.value);
            }}
          />
        )}
      </Field>
      <fieldset>
        <legend className="mb-1">{words.priority}</legend>
        <div className="flex flex-wrap gap-4">
          {PRIORITIES.map((value) => (
            <label key={value} className="flex items-center gap-2">
              <input
                type="radio"
                name="priority-new"
                value={value}
                checked={priority === value}
                onChange={() => {
                  setPriority(value);
                }}
              />
              {words.priorities[value]}
            </label>
          ))}
        </div>
      </fieldset>
      <div>
        <button
          type="button"
          className={button}
          aria-label={`${shared.add}: ${words.addHeading.toLowerCase()}`}
          disabled={adding.busy}
          onClick={() => {
            const typed = name.trim();
            if (typed === "") {
              adding.refuse(shared.nameMissing);
              return;
            }
            adding.save({ name: typed, ...(priority === "normal" ? {} : { priority }) }, () => {
              setName("");
              setPriority("normal");
            });
          }}
        >
          {shared.add}
        </button>
      </div>
      <Outcome saving={adding} />
    </fieldset>
  );
}
