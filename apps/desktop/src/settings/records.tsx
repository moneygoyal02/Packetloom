import { useEffect, type ReactNode } from "react";
import { useStore } from "zustand";

import type { RecordStore } from "../state/recordStore";
import { strings } from "../strings";

const words = strings.settings.records;

export interface RecordsPageProps<T extends { id: number }> {
  label: string;
  /** Whether the engine lists the capability for records of this kind. */
  served: boolean;
  notServed: string;
  intro: string;
  store: RecordStore<T>;
  /** What is shown when the records are read and there are none. */
  none: string;
  /** One record, as its form. */
  children(rows: readonly T[]): ReactNode;
  /** The form that adds one, below the records. */
  adding: ReactNode;
}

/**
 * The frame of a page of records (Phase 6, subphase 6F): what it says of an engine that does
 * not serve them, while they are read and where they could not be read, and the records with
 * the form that adds one. The records are read when the page is shown, so that a page that is
 * opened a while after the window shows what is on record now.
 */
export function RecordsPage<T extends { id: number }>({
  label,
  served,
  notServed,
  intro,
  store,
  none,
  children,
  adding,
}: RecordsPageProps<T>) {
  const records = useStore(store.state);
  useEffect(() => {
    if (served) {
      store.readAgain();
    }
  }, [store, served]);
  if (!served || records.phase === "not_served") {
    return (
      <section aria-label={label}>
        <p className="text-content-muted">{notServed}</p>
      </section>
    );
  }
  return (
    <section aria-label={label} className="flex flex-col gap-5">
      <p className="text-xs text-content-muted">{intro}</p>
      {records.phase === "loading" && <p className="text-content-muted">{words.reading}</p>}
      {records.phase === "failed" && (
        <p role="alert" className="text-danger">
          {words.notRead(records.failure ?? "")}
        </p>
      )}
      {records.phase === "ready" && records.rows.length === 0 && (
        <p className="text-content-muted">{none}</p>
      )}
      {children(records.rows)}
      {adding}
    </section>
  );
}

/** Words typed with spaces between them, each once, in their order. */
export function wordsOf(text: string): string[] {
  const seen = new Set<string>();
  const found: string[] = [];
  for (const word of text.split(/\s+/u)) {
    const trimmed = word.trim();
    if (trimmed !== "" && !seen.has(trimmed)) {
      seen.add(trimmed);
      found.push(trimmed);
    }
  }
  return found;
}
