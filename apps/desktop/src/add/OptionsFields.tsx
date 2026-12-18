import { LIMITS, type ConflictPolicy, type Priority } from "@dlm/protocol";
import { useEffect, useId, useRef, useState, type RefObject } from "react";

import { LIMIT_UNITS } from "../settings/limitInput";
import type { OptionValues } from "../state/adding";
import { formatBytes } from "../state/format";
import { strings } from "../strings";

const CONFLICT_POLICIES: readonly ConflictPolicy[] = ["ask", "rename", "overwrite", "skip"];
const PRIORITIES: readonly Priority[] = ["low", "normal", "high"];

export interface OptionsFieldsProps {
  values: OptionValues;
  onChange(change: Partial<OptionValues>): void;
  /** The dialog adds one address: a name and a digest are for one file. */
  forOne: boolean;
  /**
   * The fields of the user and of the password. What they hold is read out of them when the
   * request is made, and is held nowhere else: not in the state of the page, and in the
   * document only for as long as the dialog is open.
   */
  user: RefObject<HTMLInputElement | null>;
  password: RefObject<HTMLInputElement | null>;
  /** What is wrong with one of these fields, where the page can tell. */
  problem: string | null;
  /**
   * Fetches the text of a checksum file at an address, through the engine (docs/roadmap.md,
   * D85). Left out: the button for it is not offered. Rejects with the engine's reason.
   */
  fetchChecksum?: ((url: string) => Promise<string>) | undefined;
  /** Whether the engine serves limits: the field of the download's own limit is offered then. */
  servesLimits?: boolean | undefined;
}

const FIELD = "w-full rounded border border-line bg-surface px-2 py-1";
const LABEL = "mb-1 block text-content-muted";
const NOTE = "mt-1 text-xs text-content-muted";

/**
 * What a download can be given beside its address and its folder (docs/api.md, section 1.9),
 * folded away until it is asked for: a download needs none of it. A field that is left as it
 * is, is left out of the request, and the engine decides as it does for a request that says
 * nothing.
 *
 * **A user and a password** are typed into fields that are told not to be remembered. They go
 * to the engine in the one request that adds the download, and the page keeps neither
 * (docs/phase-5b-plan.md, section 8, checks 3 and 4).
 */
export function OptionsFields({
  values,
  onChange,
  forOne,
  user,
  password,
  problem,
  fetchChecksum,
  servesLimits = false,
}: OptionsFieldsProps) {
  const [open, setOpen] = useState(false);
  const id = useId();
  const of = (name: string) => `${id}-${name}`;
  // What is wrong with a field is not said behind a fold.
  const unfolded = open || problem !== null;
  /** The address of a checksum file, and what became of fetching it. */
  const [checksumAddress, setChecksumAddress] = useState("");
  const [fetching, setFetching] = useState<
    | { readonly kind: "idle" }
    | { readonly kind: "busy" }
    | { readonly kind: "said"; readonly text: string }
  >({ kind: "idle" });
  /** Whether the dialog is still there: an answer that comes after it has closed is dropped. */
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);

  const fetchTheChecksum = () => {
    if (fetchChecksum === undefined || fetching.kind === "busy") {
      return;
    }
    const url = checksumAddress.trim();
    if (url === "") {
      setFetching({ kind: "said", text: strings.options.fetchAddressMissing });
      return;
    }
    setFetching({ kind: "busy" });
    fetchChecksum(url).then(
      (text) => {
        if (!here.current) {
          return;
        }
        onChange({ checksumText: text });
        setFetching({
          kind: "said",
          text: strings.options.fetched(formatBytes(new TextEncoder().encode(text).length)),
        });
      },
      (error: unknown) => {
        if (here.current) {
          setFetching({
            kind: "said",
            text: strings.options.notFetched(
              error instanceof Error ? error.message : String(error),
            ),
          });
        }
      },
    );
  };

  return (
    <details
      className="mt-4 rounded border border-line"
      open={unfolded}
      onToggle={(event) => {
        setOpen(event.currentTarget.open);
      }}
    >
      <summary className="cursor-default px-3 py-2">{strings.options.more}</summary>
      <div className="flex flex-col gap-3 border-t border-line p-3">
        {problem !== null && (
          <p role="alert" className="text-danger">
            {problem}
          </p>
        )}

        {forOne && (
          <div>
            <label htmlFor={of("name")} className={LABEL}>
              {strings.options.name}
            </label>
            <input
              id={of("name")}
              type="text"
              className={FIELD}
              value={values.fileName}
              autoComplete="off"
              spellCheck={false}
              aria-describedby={of("name-note")}
              onChange={(event) => {
                onChange({ fileName: event.target.value });
              }}
            />
            <p id={of("name-note")} className={NOTE}>
              {strings.options.nameNote}
            </p>
          </div>
        )}

        <div className="grid grid-cols-2 gap-3">
          <div>
            <label htmlFor={of("conflict")} className={LABEL}>
              {strings.options.conflict}
            </label>
            <select
              id={of("conflict")}
              className={FIELD}
              value={values.conflictPolicy}
              onChange={(event) => {
                onChange({ conflictPolicy: event.target.value as ConflictPolicy });
              }}
            >
              {CONFLICT_POLICIES.map((policy) => (
                <option key={policy} value={policy}>
                  {strings.options.conflictOptions[policy]}
                </option>
              ))}
            </select>
          </div>
          <div>
            <label htmlFor={of("priority")} className={LABEL}>
              {strings.options.priority}
            </label>
            <select
              id={of("priority")}
              className={FIELD}
              value={values.priority}
              onChange={(event) => {
                onChange({ priority: event.target.value as Priority });
              }}
            >
              {PRIORITIES.map((priority) => (
                <option key={priority} value={priority}>
                  {strings.options.priorityOptions[priority]}
                </option>
              ))}
            </select>
          </div>
          <div>
            <label htmlFor={of("connections")} className={LABEL}>
              {strings.options.connections}
            </label>
            <input
              id={of("connections")}
              type="text"
              inputMode="numeric"
              className={FIELD}
              value={values.maxConnections}
              autoComplete="off"
              aria-describedby={of("connections-note")}
              onChange={(event) => {
                onChange({ maxConnections: event.target.value });
              }}
            />
            <p id={of("connections-note")} className={NOTE}>
              {strings.options.connectionsNote(String(LIMITS.connectionsPerDownload))}
            </p>
          </div>
          <div>
            <label htmlFor={of("size-cap")} className={LABEL}>
              {strings.options.sizeCap}
            </label>
            <input
              id={of("size-cap")}
              type="text"
              inputMode="numeric"
              className={FIELD}
              value={values.sizeCap}
              autoComplete="off"
              aria-describedby={of("size-cap-note")}
              onChange={(event) => {
                onChange({ sizeCap: event.target.value });
              }}
            />
            <p id={of("size-cap-note")} className={NOTE}>
              {strings.options.sizeCapNote}
            </p>
          </div>
        </div>

        <div>
          <label htmlFor={of("referrer")} className={LABEL}>
            {strings.options.referrer}
          </label>
          <input
            id={of("referrer")}
            type="text"
            inputMode="url"
            className={FIELD}
            value={values.referrer}
            autoComplete="off"
            autoCapitalize="off"
            spellCheck={false}
            onChange={(event) => {
              onChange({ referrer: event.target.value });
            }}
          />
        </div>

        {forOne && (
          <div>
            <label htmlFor={of("digest")} className={LABEL}>
              {strings.options.digest}
            </label>
            <input
              id={of("digest")}
              type="text"
              className={FIELD}
              value={values.digest}
              autoComplete="off"
              autoCapitalize="off"
              spellCheck={false}
              aria-describedby={of("digest-note")}
              onChange={(event) => {
                onChange({ digest: event.target.value });
              }}
            />
            <p id={of("digest-note")} className={NOTE}>
              {strings.options.digestNote}
            </p>
          </div>
        )}
        <div>
          <label htmlFor={of("checksums")} className={LABEL}>
            {forOne ? strings.options.checksumText : strings.options.checksumTextForMany}
          </label>
          <textarea
            id={of("checksums")}
            rows={2}
            className={`${FIELD} font-mono text-xs`}
            value={values.checksumText}
            autoComplete="off"
            autoCapitalize="off"
            spellCheck={false}
            aria-describedby={of("checksums-note")}
            onChange={(event) => {
              onChange({ checksumText: event.target.value });
            }}
          />
          <p id={of("checksums-note")} className={NOTE}>
            {forOne ? strings.options.checksumTextNote : strings.options.checksumTextForManyNote}
          </p>
          {fetchChecksum !== undefined && (
            <div className="mt-2">
              <label htmlFor={of("checksum-address")} className={LABEL}>
                {strings.options.fetchChecksumAddress}
              </label>
              <div className="flex gap-2">
                <input
                  id={of("checksum-address")}
                  type="text"
                  inputMode="url"
                  className={FIELD}
                  value={checksumAddress}
                  autoComplete="off"
                  autoCapitalize="off"
                  spellCheck={false}
                  aria-describedby={of("checksum-address-note")}
                  onChange={(event) => {
                    setChecksumAddress(event.target.value);
                  }}
                />
                <button
                  type="button"
                  className="shrink-0 whitespace-nowrap rounded border border-line px-3 py-1 aria-disabled:opacity-60"
                  aria-disabled={fetching.kind === "busy" ? true : undefined}
                  onClick={fetchTheChecksum}
                >
                  {fetching.kind === "busy"
                    ? strings.options.fetching
                    : strings.options.fetchChecksum}
                </button>
              </div>
              <p id={of("checksum-address-note")} className={NOTE}>
                {strings.options.fetchChecksumNote}
              </p>
              <p role="status" className={NOTE}>
                {fetching.kind === "said" ? fetching.text : ""}
              </p>
            </div>
          )}
        </div>

        {servesLimits && (
          <div>
            <label htmlFor={of("speed-limit")} className={LABEL}>
              {forOne ? strings.options.speedLimit : strings.options.speedLimitMany}
            </label>
            <div className="flex gap-2">
              <input
                id={of("speed-limit")}
                type="text"
                inputMode="numeric"
                className={FIELD}
                value={values.speedLimit}
                autoComplete="off"
                aria-describedby={of("speed-limit-note")}
                onChange={(event) => {
                  onChange({ speedLimit: event.target.value });
                }}
              />
              <label htmlFor={of("speed-limit-unit")} className="sr-only">
                {strings.settings.limit.unit}
              </label>
              <select
                id={of("speed-limit-unit")}
                className="rounded border border-line bg-surface px-2 py-1"
                value={String(values.speedLimitUnit)}
                onChange={(event) => {
                  onChange({ speedLimitUnit: Number(event.target.value) });
                }}
              >
                {LIMIT_UNITS.map(([name, bytes]) => (
                  <option key={name} value={String(bytes)}>
                    {name}
                  </option>
                ))}
              </select>
            </div>
            <p id={of("speed-limit-note")} className={NOTE}>
              {strings.options.speedLimitNote}
            </p>
          </div>
        )}

        <fieldset aria-describedby={of("sign-in-note")}>
          <legend className={LABEL}>{strings.options.signIn}</legend>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label htmlFor={of("user")} className={LABEL}>
                {strings.options.user}
              </label>
              <input
                ref={user}
                id={of("user")}
                type="text"
                className={FIELD}
                maxLength={LIMITS.credentialBytes}
                autoComplete="off"
                autoCapitalize="off"
                spellCheck={false}
              />
            </div>
            <div>
              <label htmlFor={of("password")} className={LABEL}>
                {strings.options.password}
              </label>
              <input
                ref={password}
                id={of("password")}
                type="password"
                className={FIELD}
                maxLength={LIMITS.credentialBytes}
                autoComplete="off"
              />
            </div>
          </div>
          <p id={of("sign-in-note")} className={NOTE}>
            {strings.options.signInNote}
          </p>
        </fieldset>

        <label className="flex items-start gap-2">
          <input
            type="checkbox"
            className="mt-1"
            checked={values.startPaused}
            onChange={(event) => {
              onChange({ startPaused: event.target.checked });
            }}
          />
          <span>{forOne ? strings.options.startPaused : strings.options.startPausedMany}</span>
        </label>
      </div>
    </details>
  );
}
