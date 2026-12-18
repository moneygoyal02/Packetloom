import type {
  CreateScheduleParams,
  OnComplete,
  Queue,
  Recurrence,
  ResourceMode,
  Schedule,
  StartActions,
  UpdateScheduleParams,
  Weekday,
} from "@dlm/protocol";
import { useId, useState } from "react";
import { useStore } from "zustand";

import type { EngineConnection } from "../bridge/engine";
import { formatMoment } from "../state/format";
import type { RecordStore } from "../state/recordStore";
import { strings } from "../strings";
import { LimitInput, useLimitInput, type LimitInputState } from "./limitInput";
import { button, field, Outcome, useSaving } from "./pages";
import { RecordsPage } from "./records";

const words = strings.settings.schedules;
const shared = strings.settings.records;
const KINDS = ["once", "daily", "weekly"] as const;
const WEEKDAYS: readonly Weekday[] = [
  "monday",
  "tuesday",
  "wednesday",
  "thursday",
  "friday",
  "saturday",
  "sunday",
];
const MODES: readonly ResourceMode[] = ["economy", "balanced", "performance"];
/** The two words of `on_complete` an engine serves today (docs/roadmap.md, D98). */
const ON_COMPLETE: readonly OnComplete[] = ["none", "quit_app"];

const TIME = /^([01]\d|2[0-3]):[0-5]\d$/u;
const MOMENT = /^\d{4}-\d{2}-\d{2}[ T]([01]\d|2[0-3]):[0-5]\d$/u;

export interface SchedulesPageProps {
  connection: EngineConnection;
  schedules: RecordStore<Schedule>;
  queues: RecordStore<Queue>;
  /** Whether the engine lists the capability `scheduler`. */
  served: boolean;
}

/**
 * The page of the schedules (Phase 6, subphase 6F; docs/phase-6-plan.md, section 4.8): each
 * schedule as a form with its start, its stop, its recurrence and days, its queues, what its
 * start holds in force, what happens at the end of its window and whether it is enabled, saved
 * with its button; the next moments as the engine computes them; and the form that adds one.
 *
 * The form says "starts now" of a schedule whose start has passed today and whose window is
 * open (docs/roadmap.md, D106): such a schedule fires as soon as it is saved. And it says that
 * a window without a stop ends when the queues have nothing left to do, which is when the end
 * of the window fires and, where it is chosen, the program quits.
 */
export function SchedulesPage({ connection, schedules, queues, served }: SchedulesPageProps) {
  const theQueues = useStore(queues.state, (state) => state.rows);
  return (
    <RecordsPage
      label={strings.settings.pageNames.schedules}
      served={served}
      notServed={words.notServed}
      intro={words.intro}
      store={schedules}
      none={words.none}
      adding={<ScheduleForm schedule={null} queues={theQueues} connection={connection} />}
    >
      {(rows) =>
        rows.map((schedule) => (
          <ScheduleForm
            key={schedule.id}
            schedule={schedule}
            queues={theQueues}
            connection={connection}
          />
        ))
      }
    </RecordsPage>
  );
}

/** A time as the engine writes it, as the field shows it: the "T" of a moment is a space. */
function shownTime(time: string | undefined): string {
  return time === undefined ? "" : time.replace("T", " ");
}

/** A time as the field holds it, as the engine takes it. */
function engineTime(typed: string): string {
  return typed.trim().replace(" ", "T");
}

/** The minutes since midnight of a time of day, or of the time of a moment. */
function minutesOf(time: string): number {
  const clock = time.slice(-5);
  return Number(clock.slice(0, 2)) * 60 + Number(clock.slice(3, 5));
}

/** What the form holds. */
interface Form {
  readonly name: string;
  readonly start: string;
  readonly stop: string;
  readonly kind: Recurrence["kind"];
  readonly days: readonly Weekday[];
  readonly queues: readonly number[];
  readonly mode: ResourceMode | "";
  readonly onComplete: OnComplete;
  readonly enabled: boolean;
}

function formOf(schedule: Schedule | null): Form {
  return {
    name: schedule?.name ?? "",
    start: shownTime(schedule?.start),
    stop: shownTime(schedule?.stop),
    kind: schedule?.recurrence.kind ?? "daily",
    days: schedule?.recurrence.kind === "weekly" ? schedule.recurrence.days : [],
    queues: schedule?.queues ?? [],
    mode: schedule?.on_start.mode ?? "",
    onComplete: schedule?.on_complete ?? "none",
    enabled: schedule?.enabled ?? true,
  };
}

/**
 * Whether a schedule as the form holds it would fire as soon as it is saved: its start has
 * passed today, it fires today, and its window is open, which a window without a stop always
 * is from its start (docs/roadmap.md, D106, point 1). A schedule that fires once names a moment
 * to come, or the engine refuses it.
 */
export function startsNow(
  form: Pick<Form, "start" | "stop" | "kind" | "days" | "enabled">,
  now: Date,
): boolean {
  if (!form.enabled || form.kind === "once" || !TIME.test(form.start.trim())) {
    return false;
  }
  const today = WEEKDAYS[(now.getDay() + 6) % 7];
  if (form.kind === "weekly" && (today === undefined || !form.days.includes(today))) {
    return false;
  }
  const minute = now.getHours() * 60 + now.getMinutes();
  const start = minutesOf(form.start.trim());
  if (start > minute) {
    return false;
  }
  const stop = form.stop.trim();
  if (stop === "" || !TIME.test(stop)) {
    return true;
  }
  const end = minutesOf(stop);
  // A stop before the start is a window that runs past midnight: it is open now.
  return end < start || minute < end;
}

/** What is wrong with the form, where the page can tell before the engine is asked. */
function problemOf(form: Form, limit: LimitInputState): string | null {
  if (form.name.trim() === "") {
    return shared.nameMissing;
  }
  const start = form.start.trim();
  if (start === "") {
    return words.startMissing;
  }
  const once = form.kind === "once";
  if (!(once ? MOMENT : TIME).test(start)) {
    return words.startWrong;
  }
  const stop = form.stop.trim();
  if (stop !== "" && !(once ? MOMENT : TIME).test(stop)) {
    return words.stopWrong;
  }
  if (form.kind === "weekly" && form.days.length === 0) {
    return words.daysMissing;
  }
  if (form.queues.length === 0) {
    return words.queuesNone;
  }
  if (limit.read().kind === "wrong") {
    return strings.settings.limit.empty;
  }
  return null;
}

function recurrenceOf(form: Form): Recurrence {
  if (form.kind === "weekly") {
    return { kind: "weekly", days: WEEKDAYS.filter((day) => form.days.includes(day)) };
  }
  return { kind: form.kind };
}

function startActionsOf(form: Form, limit: LimitInputState): StartActions {
  const read = limit.read();
  return {
    ...(read.kind === "bytes" ? { speed_limit: read.bytes } : {}),
    ...(form.mode === "" ? {} : { mode: form.mode }),
  };
}

/**
 * What is said of when a schedule fires: its next start, or that it does not fire again; its
 * next stop and its last start, where there are such. One text, so that a screen reader and
 * a test read one sentence, and not its pieces (`scripts/common.ps1`, `Get-GroupTexts`).
 */
function momentsOf(schedule: Schedule): string {
  const parts = [
    schedule.next_start === undefined
      ? words.nextNone
      : words.nextStart(formatMoment(schedule.next_start)),
  ];
  if (schedule.next_stop !== undefined) {
    parts.push(words.nextStop(formatMoment(schedule.next_stop)));
  }
  if (schedule.last_start_fired_at !== undefined) {
    parts.push(words.lastStart(formatMoment(schedule.last_start_fired_at)));
  }
  return parts.join(" ");
}

function ScheduleForm({
  schedule,
  queues,
  connection,
}: {
  /** The schedule the form is for, or `null` for the form that adds one. */
  schedule: Schedule | null;
  queues: readonly Queue[];
  connection: EngineConnection;
}) {
  const [form, setForm] = useState<Form>(() => formOf(schedule));
  const limit = useLimitInput(schedule?.on_start.speed_limit);
  const [removing, setRemoving] = useState(false);
  const saving = useSaving((params: CreateScheduleParams | UpdateScheduleParams) =>
    "id" in params
      ? connection.call("schedules.update", params)
      : connection.call("schedules.create", params),
  );
  const deleting = useSaving((id: number) => connection.call("schedules.delete", { id }));
  const headingId = useId();
  const ids = useId();
  const of = (name: string) => `${ids}-${name}`;
  const change = (part: Partial<Form>) => {
    setForm((before) => ({ ...before, ...part }));
  };
  const heading = schedule === null ? words.addHeading : schedule.name;
  const now = startsNow(form, new Date());

  const save = () => {
    const problem = problemOf(form, limit);
    if (problem !== null) {
      saving.refuse(problem);
      return;
    }
    const stop = engineTime(form.stop);
    const common = {
      name: form.name.trim(),
      start: engineTime(form.start),
      recurrence: recurrenceOf(form),
      queues: [...form.queues],
      on_start: startActionsOf(form, limit),
      on_complete: form.onComplete,
      enabled: form.enabled,
    };
    if (schedule === null) {
      saving.save({ ...common, ...(stop === "" ? {} : { stop }) }, () => {
        setForm(formOf(null));
        limit.reset(undefined);
      });
      return;
    }
    const update: UpdateScheduleParams = { id: schedule.id, ...common };
    if (stop !== "") {
      update.stop = stop;
    } else if (schedule.stop !== undefined) {
      update.clear = ["stop"];
    }
    saving.save(update);
  };

  return (
    <fieldset
      aria-labelledby={headingId}
      className="flex flex-col gap-3 rounded border border-line p-3"
    >
      <legend id={headingId} className="px-1 font-semibold">
        {heading}
      </legend>
      {schedule !== null && <p className="text-content-muted">{momentsOf(schedule)}</p>}
      <div className="grid grid-cols-2 gap-3">
        <div className="flex flex-col gap-1">
          <label htmlFor={of("name")}>{shared.name}</label>
          <input
            id={of("name")}
            className={field}
            value={form.name}
            maxLength={64}
            spellCheck={false}
            onChange={(event) => {
              change({ name: event.target.value });
            }}
          />
        </div>
        <label className="flex items-center gap-2 self-end pb-1">
          <input
            type="checkbox"
            checked={form.enabled}
            onChange={(event) => {
              change({ enabled: event.target.checked });
            }}
          />
          {words.enabled}
        </label>
        <div className="flex flex-col gap-1">
          <label htmlFor={of("start")}>{words.start}</label>
          <input
            id={of("start")}
            className={field}
            value={form.start}
            placeholder={form.kind === "once" ? "YYYY-MM-DD HH:MM" : "HH:MM"}
            aria-describedby={of("start-note")}
            spellCheck={false}
            onChange={(event) => {
              change({ start: event.target.value });
            }}
          />
          <p id={of("start-note")} className="text-xs text-content-muted">
            {words.startNote}
          </p>
        </div>
        <div className="flex flex-col gap-1">
          <label htmlFor={of("stop")}>{words.stop}</label>
          <input
            id={of("stop")}
            className={field}
            value={form.stop}
            placeholder={form.kind === "once" ? "YYYY-MM-DD HH:MM" : "HH:MM"}
            aria-describedby={of("stop-note")}
            spellCheck={false}
            onChange={(event) => {
              change({ stop: event.target.value });
            }}
          />
          <p id={of("stop-note")} className="text-xs text-content-muted">
            {words.stopNote}
          </p>
        </div>
      </div>
      {now && (
        <p role="status" className="font-semibold">
          {words.startsNow}
        </p>
      )}
      <fieldset>
        <legend className="mb-1">{words.recurrence}</legend>
        <div className="flex flex-wrap gap-4">
          {KINDS.map((kind) => (
            <label key={kind} className="flex items-center gap-2">
              <input
                type="radio"
                name={of("kind")}
                value={kind}
                checked={form.kind === kind}
                onChange={() => {
                  change({ kind });
                }}
              />
              {words.recurrences[kind]}
            </label>
          ))}
        </div>
        {form.kind === "weekly" && (
          <div className="mt-1 flex flex-wrap gap-3">
            {WEEKDAYS.map((day) => (
              <label key={day} className="flex items-center gap-1">
                <input
                  type="checkbox"
                  checked={form.days.includes(day)}
                  onChange={(event) => {
                    change({
                      days: event.target.checked
                        ? [...form.days, day]
                        : form.days.filter((one) => one !== day),
                    });
                  }}
                />
                {words.days[day]}
              </label>
            ))}
          </div>
        )}
      </fieldset>
      <fieldset>
        <legend className="mb-1">{words.queues}</legend>
        <div className="flex flex-wrap gap-3">
          {queues.map((queue) => (
            <label key={queue.id} className="flex items-center gap-1">
              <input
                type="checkbox"
                checked={form.queues.includes(queue.id)}
                onChange={(event) => {
                  change({
                    queues: event.target.checked
                      ? [...form.queues, queue.id]
                      : form.queues.filter((one) => one !== queue.id),
                  });
                }}
              />
              {queue.name}
            </label>
          ))}
        </div>
      </fieldset>
      <div className="grid grid-cols-2 gap-3">
        <LimitInput label={words.limit} input={limit} note={words.limitNote} />
        <div className="flex flex-col gap-1">
          <label htmlFor={of("mode")}>{words.mode}</label>
          <select
            id={of("mode")}
            className={field}
            value={form.mode}
            onChange={(event) => {
              change({ mode: event.target.value as ResourceMode | "" });
            }}
          >
            <option value="">{words.modeAsSet}</option>
            {MODES.map((mode) => (
              <option key={mode} value={mode}>
                {strings.settings.modeOptions[mode]}
              </option>
            ))}
          </select>
        </div>
      </div>
      <fieldset>
        <legend className="mb-1">{words.onComplete}</legend>
        <div className="flex flex-wrap gap-4">
          {ON_COMPLETE.map((choice) => (
            <label key={choice} className="flex items-center gap-2">
              <input
                type="radio"
                name={of("complete")}
                value={choice}
                checked={form.onComplete === choice}
                onChange={() => {
                  change({ onComplete: choice });
                }}
              />
              {words.onCompleteOptions[choice as "none" | "quit_app"]}
            </label>
          ))}
        </div>
        <p className="mt-1 text-xs text-content-muted">{words.notOffered}</p>
      </fieldset>
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          className={button}
          aria-label={
            schedule === null
              ? `${shared.add}: ${words.addHeading.toLowerCase()}`
              : words.save(schedule.name)
          }
          disabled={saving.busy}
          onClick={save}
        >
          {schedule === null ? shared.add : strings.settings.save}
        </button>
        {schedule !== null && (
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
      {removing && schedule !== null && (
        <div
          role="alertdialog"
          aria-label={words.removeTitle(schedule.name)}
          className="rounded border border-danger p-3"
        >
          <p className="font-semibold">{words.removeTitle(schedule.name)}</p>
          <p className="mt-1 text-content-muted">{words.removeBody}</p>
          <div className="mt-3 flex gap-2">
            <button
              type="button"
              className={button}
              onClick={() => {
                setRemoving(false);
              }}
            >
              {shared.cancel}
            </button>
            <button
              type="button"
              className="rounded border border-danger px-3 py-1 text-danger disabled:opacity-50"
              disabled={deleting.busy}
              onClick={() => {
                deleting.save(schedule.id, () => {
                  setRemoving(false);
                });
              }}
            >
              {deleting.busy ? shared.removing : shared.remove}
            </button>
          </div>
          {deleting.problem !== null && (
            <p role="alert" className="mt-1 text-danger">
              {shared.notRemoved(deleting.problem)}
            </p>
          )}
        </div>
      )}
    </fieldset>
  );
}
