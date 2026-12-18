import type { Category, DownloadCounts, Queue } from "@dlm/protocol";
import { useId } from "react";

import { formatCount } from "../state/format";
import { countOf, GROUPS, type GroupId } from "../state/groups";
import type { Records } from "../state/recordStore";
import { strings } from "../strings";

export interface GroupsNavProps {
  /** The counts as the engine last gave them. `null` until it has counted. */
  counts: DownloadCounts | null;
  /** The group the list shows, or `null` while a queue is shown. */
  shown: GroupId | null;
  onChoose(group: GroupId): void;
  /** The queues, as the page holds them (Phase 6, subphase 6F). */
  queues: Records<Queue>;
  /** The queue the list shows, or `null` while a group of the states is shown. */
  shownQueue: number | null;
  onChooseQueue(id: number): void;
  /** Whether the groups of the queues are shown at all: what the interface remembers. */
  queuesShown: boolean;
  onShowQueues(shown: boolean): void;
  /** The categories, for the filter beside the groups. */
  categories: Records<Category>;
  /** The category the list is held to, or `null` for every download. */
  category: number | null;
  onChooseCategory(id: number | null): void;
}

const BUTTON =
  "flex w-full items-baseline rounded px-2 py-1 text-left aria-[current=page]:bg-surface-muted aria-[current=page]:font-semibold";
const HEADING = "mb-1 mt-3 px-2 text-xs font-semibold uppercase text-content-muted";
const SMALL_BUTTON = "mt-1 rounded px-2 py-0.5 text-left text-xs text-content-muted";

/** How many downloads a queue's group shows: those that wait for a place and those at work. */
export function countOfQueue(queue: Queue): number {
  return queue.counts.waiting + queue.counts.active;
}

/**
 * The groups beside the list: sets of states, each with how many downloads it holds
 * (docs/phase-5b-plan.md, section 4.2); below them one group for each queue, with how many
 * of its downloads wait or are at work, and a filter by category (docs/phase-6-plan.md,
 * section 4.8). The counts are the engine's, from one request each; the page adds up the states
 * of a group and counts no rows. Until the engine has counted, a group has its name and no
 * number.
 *
 * An engine that serves no queues, or no categories, is said to serve none, and nothing is
 * shown in their place.
 */
export function GroupsNav({
  counts,
  shown,
  onChoose,
  queues,
  shownQueue,
  onChooseQueue,
  queuesShown,
  onShowQueues,
  categories,
  category,
  onChooseCategory,
}: GroupsNavProps) {
  const filterId = useId();
  const queuesHeading = useId();
  return (
    <>
      <ul className="flex flex-col gap-1">
        {GROUPS.map((group) => (
          <li key={group}>
            <button
              type="button"
              aria-current={group === shown ? "page" : undefined}
              className={BUTTON}
              onClick={() => {
                onChoose(group);
              }}
            >
              <span className="min-w-0 flex-1 truncate">{strings.groups[group]}</span>
              {counts !== null && (
                <>
                  {/* A space of its own, so that the name of the button reads "Paused 12" to
                      whoever hears it, however the two parts are laid out. */}{" "}
                  <span className="shrink-0 pl-2 tabular-nums text-content-muted">
                    {formatCount(countOf(group, counts))}
                  </span>
                </>
              )}
            </button>
          </li>
        ))}
      </ul>

      {queues.phase !== "not_served" && (
        <section aria-labelledby={queuesHeading}>
          <h2 id={queuesHeading} className={HEADING}>
            {strings.groups.queues}
          </h2>
          {queuesShown && (
            <ul className="flex flex-col gap-1">
              {queues.rows.map((queue) => (
                <li key={queue.id}>
                  <button
                    type="button"
                    aria-current={queue.id === shownQueue ? "page" : undefined}
                    className={BUTTON}
                    title={queue.running ? undefined : strings.groups.idleQueue}
                    onClick={() => {
                      onChooseQueue(queue.id);
                    }}
                  >
                    <span className="min-w-0 flex-1 truncate">{queue.name}</span>
                    {!queue.running && (
                      <>
                        {" "}
                        <span className="shrink-0 pl-1 text-xs text-content-muted">
                          {strings.groups.idle}
                        </span>
                      </>
                    )}{" "}
                    <span className="shrink-0 pl-2 tabular-nums text-content-muted">
                      {formatCount(countOfQueue(queue))}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
          {queues.phase === "failed" && queuesShown && (
            <p role="alert" className="px-2 text-xs text-danger">
              {strings.groups.queuesNotRead(queues.failure ?? "")}
            </p>
          )}
          <button
            type="button"
            className={SMALL_BUTTON}
            aria-pressed={queuesShown}
            onClick={() => {
              onShowQueues(!queuesShown);
            }}
          >
            {queuesShown ? strings.groups.hideQueues : strings.groups.showQueues}
          </button>
        </section>
      )}

      {categories.phase !== "not_served" && (
        <div className="mt-3 px-2">
          <label
            htmlFor={filterId}
            className="mb-1 block text-xs font-semibold uppercase text-content-muted"
          >
            {strings.groups.category}
          </label>
          <select
            id={filterId}
            className="w-full rounded border border-line bg-surface px-1 py-0.5"
            value={category === null ? "" : String(category)}
            onChange={(event) => {
              const chosen = event.target.value;
              onChooseCategory(chosen === "" ? null : Number(chosen));
            }}
          >
            <option value="">{strings.groups.everyCategory}</option>
            {categories.rows.map((one) => (
              <option key={one.id} value={String(one.id)}>
                {one.name}
              </option>
            ))}
          </select>
        </div>
      )}
    </>
  );
}
