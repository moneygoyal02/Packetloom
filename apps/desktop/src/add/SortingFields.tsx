import type { Category, Queue } from "@dlm/protocol";
import { useId } from "react";

import type { Records } from "../state/recordStore";
import { strings } from "../strings";

const FIELD = "w-full rounded border border-line bg-surface px-2 py-1";
const LABEL = "mb-1 block text-content-muted";
const NOTE = "mt-1 text-xs text-content-muted";

export interface SortingFieldsProps {
  /** The queues and the categories, as the page holds them. */
  queues: Records<Queue>;
  categories: Records<Category>;
  /** The queue that is chosen. `null`: the default queue. */
  queue: number | null;
  onQueue(queue: number | null): void;
  /** The category that is chosen. `null`: the one the engine decides on. */
  category: number | null;
  onCategory(category: number | null): void;
  /**
   * The category the engine proposes for the address, where it was asked and said one;
   * `null` where it was asked and said none; `undefined` where it was not asked. The dialog
   * for many addresses asks for none.
   */
  proposed?: number | null | undefined;
}

/**
 * The queue and the category a download is given in the dialogs that add (Phase 6, subphase
 * 6F; docs/phase-6-plan.md, section 4.8): each a choice. The queue begins as the default one;
 * the category begins as the engine's own decision, by the name or the kind of the file, and
 * the dialog says which category that would be once the server has been asked. An engine
 * that serves no queues, or no categories, is said to serve none.
 */
export function SortingFields({
  queues,
  categories,
  queue,
  onQueue,
  category,
  onCategory,
  proposed,
}: SortingFieldsProps) {
  const headingId = useId();
  const queueId = useId();
  const categoryId = useId();
  const proposedId = useId();
  const defaultQueue = queues.rows.find((one) => one.is_default);
  const proposedName =
    proposed === undefined || proposed === null
      ? undefined
      : categories.rows.find((one) => one.id === proposed)?.name;
  return (
    <section aria-labelledby={headingId} className="mt-4 grid grid-cols-2 gap-3">
      <h3 id={headingId} className="sr-only">
        {strings.sorting.heading}
      </h3>
      <div>
        <label htmlFor={queueId} className={LABEL}>
          {strings.sorting.queue}
        </label>
        {queues.phase === "not_served" ? (
          <p className={NOTE}>{strings.sorting.queuesNotServed}</p>
        ) : (
          <select
            id={queueId}
            className={FIELD}
            value={queue === null ? "" : String(queue)}
            onChange={(event) => {
              onQueue(event.target.value === "" ? null : Number(event.target.value));
            }}
          >
            {queues.rows.map((one) => (
              <option key={one.id} value={one.is_default ? "" : String(one.id)}>
                {one.is_default ? strings.sorting.defaultQueue(one.name) : one.name}
                {one.running ? "" : ` (${strings.groups.idle})`}
              </option>
            ))}
            {defaultQueue === undefined && <option value="">{strings.sorting.queue}</option>}
          </select>
        )}
      </div>
      <div>
        <label htmlFor={categoryId} className={LABEL}>
          {strings.sorting.category}
        </label>
        {categories.phase === "not_served" ? (
          <p className={NOTE}>{strings.sorting.categoriesNotServed}</p>
        ) : (
          <>
            <select
              id={categoryId}
              className={FIELD}
              value={category === null ? "" : String(category)}
              aria-describedby={proposed === undefined ? undefined : proposedId}
              onChange={(event) => {
                onCategory(event.target.value === "" ? null : Number(event.target.value));
              }}
            >
              <option value="">{strings.sorting.asTheEngineDecides}</option>
              {categories.rows.map((one) => (
                <option key={one.id} value={String(one.id)}>
                  {one.name}
                </option>
              ))}
            </select>
            {proposed !== undefined && (
              <p id={proposedId} role="status" className={NOTE}>
                {proposed === null
                  ? strings.sorting.noneProposed
                  : strings.sorting.proposed(proposedName ?? String(proposed))}
              </p>
            )}
          </>
        )}
      </div>
    </section>
  );
}
