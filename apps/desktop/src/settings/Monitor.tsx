import { useEffect, useState } from "react";

import type { GpuUse, StatsSample } from "@dlm/protocol";

import type { EngineConnection } from "../bridge/engine";
import { formatBytes, formatCount, formatRate } from "../state/format";
import type { Visibility } from "../state/visibility";
import { strings } from "../strings";

const words = strings.settings.monitor;

/** How many samples the history of the processor keeps: a minute of them. */
const HISTORY = 60;

/**
 * The resource monitor (Phase 10, subphase 10A; docs/phase-10-plan.md, section 4.1;
 * docs/architecture.md, section 12): a fold of the Resources page. While it is open and the
 * window can be seen, the page listens for `engine.stats`, which the engine sends once a second
 * to whoever follows the topic `stats` and to nobody otherwise; the listener is taken away when
 * the fold closes, when the window is hidden or minimised, and when the page goes. Nothing is
 * drawn: the sample is a table, and the history a line of text.
 */
export function Monitor({
  connection,
  visibility,
}: {
  connection: EngineConnection;
  visibility: Visibility;
}) {
  const [open, setOpen] = useState(false);
  const [seen, setSeen] = useState(visibility.isVisible());
  const [sample, setSample] = useState<StatsSample | null>(null);
  const [history, setHistory] = useState<number[]>([]);

  useEffect(() => visibility.onChange(setSeen), [visibility]);

  useEffect(() => {
    if (!open || !seen) {
      return;
    }
    let live = true;
    let end: (() => void) | null = null;
    void connection
      .on("engine.stats", (next: StatsSample) => {
        setSample(next);
        if (next.processor_tenths !== undefined) {
          const tenths = next.processor_tenths;
          setHistory((before) => [...before.slice(-(HISTORY - 1)), tenths]);
        }
      })
      .then(
        (remove) => {
          if (live) {
            end = remove;
          } else {
            remove();
          }
        },
        () => undefined,
      );
    return () => {
      live = false;
      end?.();
    };
  }, [connection, open, seen]);

  return (
    <details
      className="rounded border border-line p-3"
      onToggle={(event) => {
        setOpen(event.currentTarget.open);
      }}
    >
      <summary className="cursor-pointer font-semibold">{words.heading}</summary>
      <p className="mt-1 text-xs text-content-muted">{words.note}</p>
      {open && !seen && <p className="mt-2">{words.hidden}</p>}
      {open && seen && sample === null && (
        <p className="mt-2" role="status">
          {words.waiting}
        </p>
      )}
      {open && sample !== null && (
        <>
          <table className="mt-2 text-left" aria-label={words.table}>
            <thead>
              <tr>
                <th scope="col" className="pr-3">
                  {words.columns.what}
                </th>
                <th scope="col">{words.columns.now}</th>
              </tr>
            </thead>
            <tbody>
              {rowsOf(sample).map(([label, value]) => (
                <tr key={label}>
                  <th scope="row" className="pr-3 font-normal text-content-muted">
                    {label}
                  </th>
                  <td className="tabular-nums">{value}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <p className="mt-2 text-xs text-content-muted" aria-label={words.history}>
            {history.length === 0
              ? words.historyNone
              : history.map((tenths) => (tenths / 10).toFixed(1)).join(" ")}
          </p>
        </>
      )}
    </details>
  );
}

/** The rows of the table: a label and its value, each a text a screen reader reads. */
export function rowsOf(sample: StatsSample): readonly (readonly [string, string])[] {
  const rows = words.rows;
  const rate = (amount: number | undefined) =>
    amount === undefined ? words.notYet : formatRate(amount);
  const said = (amount: number | undefined) =>
    amount === undefined ? words.notSaid : formatBytes(amount);
  return [
    [
      rows.processor,
      sample.processor_tenths === undefined ? words.notYet : words.percent(sample.processor_tenths),
    ],
    [rows.memory, said(sample.private_bytes)],
    [rows.memoryPeak, said(sample.private_peak_bytes)],
    [
      rows.systemMemory,
      sample.system_memory_bytes === undefined || sample.system_memory_free_bytes === undefined
        ? words.notSaid
        : words.ofAll(
            formatBytes(sample.system_memory_free_bytes),
            formatBytes(sample.system_memory_bytes),
          ),
    ],
    [rows.network, formatRate(sample.network_bytes_per_second)],
    [rows.read, rate(sample.read_bytes_per_second)],
    [rows.written, rate(sample.written_bytes_per_second)],
    [
      rows.pool,
      words.ofAll(formatCount(sample.pool_blocks_in_use), formatCount(sample.pool_blocks_capacity)),
    ],
    [
      rows.poolBytes,
      words.ofAll(formatBytes(sample.pool_bytes_in_use), formatBytes(sample.pool_bytes_capacity)),
    ],
    [rows.connections, formatCount(sample.connections)],
    [
      rows.downloads,
      words.pair(formatCount(sample.downloads_active), formatCount(sample.downloads_waiting)),
    ],
    [rows.jobs, formatCount(sample.jobs_active)],
    [rows.runtime, words.pair(formatCount(sample.worker_threads), formatCount(sample.tasks_alive))],
    [rows.gpu, gpuText(sample.gpu)],
  ];
}

/** What is said of the graphics processor: `unavailable` is the one word in Phase 10. */
function gpuText(gpu: GpuUse): string {
  switch (gpu) {
    case "unavailable":
      return words.unavailable;
  }
}
