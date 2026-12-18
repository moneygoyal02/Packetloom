import { useId, useState } from "react";

import { strings } from "../strings";

/** The two units a limit is typed in. The engine counts bytes. */
export const LIMIT_UNITS = [
  ["KiB/s", 1024],
  ["MiB/s", 1024 * 1024],
] as const;

const KIBIBYTE = 1024;
const MEBIBYTE = 1024 * 1024;

/** A limit as it is typed: a number and its unit, chosen so that the number is a whole one. */
export function typedLimit(bytes: number | undefined): {
  readonly typed: string;
  readonly unit: number;
} {
  if (bytes === undefined) {
    return { typed: "", unit: KIBIBYTE };
  }
  if (bytes % MEBIBYTE === 0) {
    return { typed: String(bytes / MEBIBYTE), unit: MEBIBYTE };
  }
  return { typed: String(bytes / KIBIBYTE), unit: KIBIBYTE };
}

/** What a typed limit comes to: bytes a second, nothing, or no number at all. */
export type LimitTyped =
  | { readonly kind: "bytes"; readonly bytes: number }
  | { readonly kind: "none" }
  | { readonly kind: "wrong" };

/** The number and the unit a limit is typed as, and what they come to. */
export interface LimitInputState {
  readonly typed: string;
  readonly unit: number;
  setTyped(typed: string): void;
  setUnit(unit: number): void;
  /** Puts another limit into the fields: what the engine confirmed. */
  reset(bytes: number | undefined): void;
  read(): LimitTyped;
}

/**
 * The state of a limit that is typed as a number and a unit (Phase 6, subphase 6F). Nothing
 * typed is no limit; what is not a number above zero is wrong, and the page says so before
 * the engine is asked. Whole bytes go to the engine, which says why not where it cannot take
 * them.
 */
export function useLimitInput(bytes: number | undefined): LimitInputState {
  const [typed, setTyped] = useState(() => typedLimit(bytes).typed);
  const [unit, setUnit] = useState(() => typedLimit(bytes).unit);
  return {
    typed,
    unit,
    setTyped,
    setUnit,
    reset(value) {
      const again = typedLimit(value);
      setTyped(again.typed);
      setUnit(again.unit);
    },
    read() {
      const text = typed.trim();
      if (text === "") {
        return { kind: "none" };
      }
      const number = Number(text);
      if (!Number.isFinite(number) || number <= 0) {
        return { kind: "wrong" };
      }
      return { kind: "bytes", bytes: Math.round(number * unit) };
    },
  };
}

export interface LimitInputProps {
  label: string;
  input: LimitInputState;
  /** A line that says what the field takes, below it. */
  note?: string | undefined;
}

/** A limit as two controls: the number, and a choice of its unit. */
export function LimitInput({ label, input, note }: LimitInputProps) {
  const id = useId();
  const unitId = useId();
  const noteId = useId();
  return (
    <div className="flex flex-col gap-1">
      <div className="flex flex-wrap items-center gap-2">
        <label htmlFor={id}>{label}</label>
        <input
          id={id}
          type="number"
          min={1}
          className="w-24 rounded border border-line bg-surface px-2 py-1"
          value={input.typed}
          aria-describedby={note === undefined ? undefined : noteId}
          onChange={(event) => {
            input.setTyped(event.target.value);
          }}
        />
        <label htmlFor={unitId} className="sr-only">
          {strings.settings.limit.unit}
        </label>
        <select
          id={unitId}
          className="rounded border border-line bg-surface px-2 py-1"
          value={String(input.unit)}
          onChange={(event) => {
            input.setUnit(Number(event.target.value));
          }}
        >
          {LIMIT_UNITS.map(([name, bytes]) => (
            <option key={name} value={String(bytes)}>
              {name}
            </option>
          ))}
        </select>
      </div>
      {note !== undefined && (
        <p id={noteId} className="text-xs text-content-muted">
          {note}
        </p>
      )}
    </div>
  );
}
