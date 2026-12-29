import {
  LIMITS,
  MODE_CEILINGS,
  type ChangedSource,
  type CloseButton,
  type EngineInfo,
  type EngineSettings,
  type ProxyChange,
  type ResourceMode,
  type Settings,
  type SettingsPatch,
  type Theme,
} from "@dlm/protocol";
import { useId, useState, type ReactNode } from "react";

import type { EngineConnection } from "../bridge/engine";
import { formatBytes, formatCount, formatRate } from "../state/format";
import type { Visibility } from "../state/visibility";
import { strings } from "../strings";
import { LimitInput, useLimitInput } from "./limitInput";
import { Monitor } from "./Monitor";
import type { PickFolder } from "./SettingsDialog";
import { Snapshots } from "./Snapshots";

const words = strings.settings;
const THEMES: readonly Theme[] = ["system", "light", "dark"];
const CLOSE_BUTTONS: readonly CloseButton[] = ["tray", "quit"];
const CHANGED_SOURCES: readonly ChangedSource[] = ["start_over", "ask"];
const MODES: readonly ResourceMode[] = ["economy", "balanced", "performance"];
const PROXY_KINDS = ["system", "none", "named"] as const;

export const button = "rounded border border-line px-3 py-1 disabled:opacity-50";
export const field = "w-full rounded border border-line bg-surface px-2 py-1";

interface EnginePageProps {
  engine: EngineSettings;
  onChange(patch: SettingsPatch): void;
  change(patch: SettingsPatch): Promise<void>;
}

/** A group of options of which one is chosen; the choice is sent at once. */
function Options<T extends string>({
  legend,
  name,
  values,
  chosen,
  labelOf,
  onChoose,
}: {
  legend: string;
  name: string;
  values: readonly T[];
  chosen: T;
  labelOf(value: T): string;
  onChoose(value: T): void;
}) {
  return (
    <fieldset>
      <legend className="mb-1 font-semibold">{legend}</legend>
      {values.map((value) => (
        <label key={value} className="flex items-center gap-2 py-0.5">
          <input
            type="radio"
            name={name}
            value={value}
            checked={chosen === value}
            onChange={() => {
              onChoose(value);
            }}
          />
          {labelOf(value)}
        </label>
      ))}
    </fieldset>
  );
}

/** What a button that saves is doing, and what the engine said to it. */
export interface Saving {
  busy: boolean;
  problem: string | null;
  saved: boolean;
}

/**
 * Sends what a group saves, and keeps what the engine answered: a refusal with its reason, or
 * that it was saved. `after` runs once the engine has taken it.
 */
export function useSaving<P = SettingsPatch>(change: (patch: P) => Promise<unknown>) {
  const [state, setState] = useState<Saving>({ busy: false, problem: null, saved: false });
  const save = (patch: P, after?: () => void) => {
    setState({ busy: true, problem: null, saved: false });
    change(patch).then(
      () => {
        after?.();
        setState({ busy: false, problem: null, saved: true });
      },
      (error: unknown) => {
        setState({
          busy: false,
          problem: error instanceof Error ? error.message : String(error),
          saved: false,
        });
      },
    );
  };
  /** Says why nothing was sent: the page found the group incomplete. */
  const refuse = (problem: string) => {
    setState({ busy: false, problem, saved: false });
  };
  return { ...state, save, refuse };
}

/** What a group's button last got from the engine, said where a screen reader hears it. */
export function Outcome({ saving }: { saving: Saving }) {
  if (saving.problem !== null) {
    return (
      <p role="alert" className="mt-1 text-danger">
        {words.refused(saving.problem)}
      </p>
    );
  }
  return (
    <p role="status" className="mt-1 text-content-muted">
      {saving.busy ? words.saving : saving.saved ? words.saved : ""}
    </p>
  );
}

/** A field with its label and, where it has one, a line that says what it takes. */
export function Field({
  label,
  help,
  children,
}: {
  label: string;
  help?: string;
  children: (id: string, describedBy: string | undefined) => ReactNode;
}) {
  const id = useId();
  const helpId = useId();
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id}>{label}</label>
      {children(id, help === undefined ? undefined : helpId)}
      {help !== undefined && (
        <p id={helpId} className="text-xs text-content-muted">
          {help}
        </p>
      )}
    </div>
  );
}

export function GeneralPage({
  settings,
  onChange,
}: {
  settings: Settings;
  onChange(patch: SettingsPatch): void;
}) {
  return (
    <section aria-label={words.pageNames.general} className="flex flex-col gap-4">
      <Options
        legend={words.theme}
        name="theme"
        values={THEMES}
        chosen={settings.general.theme}
        labelOf={(theme) => words.themeOptions[theme]}
        onChoose={(theme) => {
          onChange({ general: { theme } });
        }}
      />
      <Options
        legend={words.closeButton}
        name="close-button"
        values={CLOSE_BUTTONS}
        chosen={settings.general.close_button}
        labelOf={(closeButton) => words.closeButtonOptions[closeButton]}
        onChoose={(closeButton) => {
          onChange({ general: { close_button: closeButton } });
        }}
      />
      {settings.engine !== undefined && (
        <div>
          <label className="flex items-center gap-2">
            <input
              type="checkbox"
              checked={settings.engine.background}
              onChange={(event) => {
                onChange({ engine: { background: event.target.checked } });
              }}
            />
            {words.background}
          </label>
          <p className="ml-6 text-xs text-content-muted">{words.backgroundNote}</p>
        </div>
      )}
    </section>
  );
}

export function DownloadsPage({
  engine,
  onChange,
  change,
  pickFolder,
}: EnginePageProps & { pickFolder: PickFolder | undefined }) {
  const [folder, setFolder] = useState(engine.download_folder ?? "");
  const saving = useSaving(change);
  const current = engine.download_folder;
  return (
    <section aria-label={words.pageNames.downloads} className="flex flex-col gap-5">
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1 font-semibold">{words.folder.heading}</legend>
        <p className="text-content-muted">
          {current === undefined ? words.folder.none : words.folder.current(current)}
        </p>
        <Field label={words.folder.field}>
          {(id) => (
            <input
              id={id}
              className={field}
              value={folder}
              spellCheck={false}
              onChange={(event) => {
                setFolder(event.target.value);
              }}
            />
          )}
        </Field>
        <div className="flex flex-wrap gap-2">
          {pickFolder !== undefined && (
            <button
              type="button"
              className={button}
              disabled={saving.busy}
              onClick={() => {
                const startIn = folder.trim() === "" ? undefined : folder.trim();
                pickFolder(words.folder.chooseTitle, startIn).then(
                  (chosen) => {
                    if (chosen !== null) {
                      setFolder(chosen);
                    }
                  },
                  (error: unknown) => {
                    saving.refuse(error instanceof Error ? error.message : String(error));
                  },
                );
              }}
            >
              {words.folder.choose}
            </button>
          )}
          <button
            type="button"
            className={button}
            aria-label={words.folder.save}
            disabled={saving.busy}
            onClick={() => {
              const typed = folder.trim();
              if (typed === "") {
                saving.refuse(words.folder.empty);
                return;
              }
              saving.save({ engine: { download_folder: typed } });
            }}
          >
            {words.save}
          </button>
          {current !== undefined && (
            <button
              type="button"
              className={button}
              disabled={saving.busy}
              onClick={() => {
                saving.save({ engine: { clear: ["download_folder"] } }, () => {
                  setFolder("");
                });
              }}
            >
              {words.folder.clear}
            </button>
          )}
        </div>
        <Outcome saving={saving} />
      </fieldset>
      <Options
        legend={words.changedSource}
        name="changed-source"
        values={CHANGED_SOURCES}
        chosen={engine.changed_source}
        labelOf={(choice) => words.changedSourceOptions[choice]}
        onChoose={(choice) => {
          onChange({ engine: { changed_source: choice } });
        }}
      />
    </section>
  );
}

/**
 * A ceiling of the user's own, typed and saved, or none: as many as the mode allows. The page
 * says which is in force.
 */
function Ceiling({
  label,
  value,
  most,
  ofTheMode,
  clearAs,
  patchOf,
  change,
}: {
  label: string;
  value: number | undefined;
  most: number;
  ofTheMode: number;
  clearAs: "max_active_downloads" | "max_connections_per_download";
  patchOf(count: number): SettingsPatch;
  change(patch: SettingsPatch): Promise<void>;
}) {
  const [typed, setTyped] = useState(value === undefined ? "" : String(value));
  const saving = useSaving(change);
  const id = useId();
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="mb-1 font-semibold">{label}</legend>
      <p className="text-content-muted">
        {value === undefined ? words.ceiling.ofTheMode(ofTheMode) : words.ceiling.ofYourOwn(value)}
        {value !== undefined && value > ofTheMode ? ` ${words.aboveTheMode(ofTheMode)}` : ""}
      </p>
      <div className="flex flex-wrap items-center gap-2">
        <label htmlFor={id}>{words.ceiling.field(label)}</label>
        <input
          id={id}
          type="number"
          min={1}
          max={most}
          className="w-24 rounded border border-line bg-surface px-2 py-1"
          value={typed}
          onChange={(event) => {
            setTyped(event.target.value);
          }}
        />
        <button
          type="button"
          className={button}
          aria-label={words.ceiling.save(label)}
          disabled={saving.busy}
          onClick={() => {
            if (typed.trim() === "") {
              saving.refuse(words.ceiling.empty(most));
              return;
            }
            // What is not a whole number is sent as it stands, and the engine says why not.
            saving.save(patchOf(Number(typed)));
          }}
        >
          {words.save}
        </button>
        {value !== undefined && (
          <button
            type="button"
            className={button}
            disabled={saving.busy}
            onClick={() => {
              saving.save({ engine: { clear: [clearAs] } }, () => {
                setTyped("");
              });
            }}
          >
            {words.asTheModeAllows(ofTheMode)}
          </button>
        )}
      </div>
      <Outcome saving={saving} />
    </fieldset>
  );
}

/**
 * The limit on bytes a second for everything (Phase 6, subphase 6F; docs/phase-6-plan.md,
 * section 4.4): a typed number with its unit, saved with its button, or none. What a schedule
 * holds in its place is said by the status bar, not here: the setting is the user's own.
 */
export function SpeedLimit({
  value,
  change,
}: {
  value: number | undefined;
  change(patch: SettingsPatch): Promise<void>;
}) {
  const input = useLimitInput(value);
  const saving = useSaving(change);
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="mb-1 font-semibold">{words.limit.heading}</legend>
      <p className="text-content-muted">
        {value === undefined ? words.limit.none : words.limit.ofYourOwn(formatRate(value))}
      </p>
      <div className="flex flex-wrap items-end gap-2">
        <LimitInput label={words.limit.field} input={input} />
        <button
          type="button"
          className={button}
          aria-label={words.limit.save}
          disabled={saving.busy}
          onClick={() => {
            const read = input.read();
            if (read.kind !== "bytes") {
              saving.refuse(words.limit.empty);
              return;
            }
            saving.save({ engine: { speed_limit: read.bytes } });
          }}
        >
          {words.save}
        </button>
        {value !== undefined && (
          <button
            type="button"
            className={button}
            disabled={saving.busy}
            onClick={() => {
              saving.save({ engine: { clear: ["speed_limit"] } }, () => {
                input.reset(undefined);
              });
            }}
          >
            {words.limit.clear}
          </button>
        )}
      </div>
      <p className="text-xs text-content-muted">{words.limit.note}</p>
      <Outcome saving={saving} />
    </fieldset>
  );
}

export function ConnectionsPage({
  engine,
  onChange,
  change,
  servesLimits,
}: EnginePageProps & { servesLimits: boolean }) {
  const ofTheMode = MODE_CEILINGS[engine.mode];
  return (
    <section aria-label={words.pageNames.connections} className="flex flex-col gap-5">
      {servesLimits ? (
        <SpeedLimit value={engine.speed_limit} change={change} />
      ) : (
        <p className="text-content-muted">{words.limit.notServed}</p>
      )}
      <Ceiling
        label={words.activeDownloads}
        value={engine.max_active_downloads}
        most={LIMITS.activeDownloads}
        ofTheMode={ofTheMode.activeDownloads}
        clearAs="max_active_downloads"
        patchOf={(count) => ({ engine: { max_active_downloads: count } })}
        change={change}
      />
      <Ceiling
        label={words.connectionsPerDownload}
        value={engine.max_connections_per_download}
        most={LIMITS.connectionsPerDownload}
        ofTheMode={ofTheMode.connectionsPerDownload}
        clearAs="max_connections_per_download"
        patchOf={(count) => ({ engine: { max_connections_per_download: count } })}
        change={change}
      />
      <ProxySettings engine={engine} onChange={onChange} change={change} />
    </section>
  );
}

/**
 * The way of the connections. The system's setting and no proxy are choices, sent at once. A
 * proxy of the user's is a form, sent with its button: its address, its exceptions, and a user
 * and a password that are written to the engine and never read back. Once the engine has them
 * the two fields are emptied; the page says only whether a sign-in is stored.
 */
function ProxySettings({ engine, onChange, change }: EnginePageProps) {
  const proxy = engine.proxy;
  const named = proxy.kind === "named" ? proxy : null;
  // Choosing "use this proxy" shows the form; nothing is sent before its button is pressed.
  const [editing, setEditing] = useState(false);
  const [address, setAddress] = useState(named?.address ?? "");
  const [exceptions, setExceptions] = useState(named?.exceptions ?? "");
  const [user, setUser] = useState("");
  const [password, setPassword] = useState("");
  const saving = useSaving(change);
  const removing = useSaving(change);
  const chosen = editing ? "named" : proxy.kind;

  const save = () => {
    const typed = address.trim();
    if (typed === "") {
      saving.refuse(words.proxy.addressMissing);
      return;
    }
    const signIn = user !== "" || password !== "" ? { credentials: { user, password } } : {};
    const way: ProxyChange = {
      kind: "named",
      address: typed,
      ...(exceptions.trim() === "" ? {} : { exceptions: exceptions.trim() }),
      ...signIn,
    };
    saving.save({ engine: { proxy: way } }, () => {
      setUser("");
      setPassword("");
      setEditing(false);
    });
  };

  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="mb-1 font-semibold">{words.proxy.heading}</legend>
      {PROXY_KINDS.map((kind) => (
        <label key={kind} className="flex items-center gap-2 py-0.5">
          <input
            type="radio"
            name="proxy"
            value={kind}
            checked={chosen === kind}
            onChange={() => {
              if (kind === "named") {
                setEditing(true);
                return;
              }
              setEditing(false);
              onChange({ engine: { proxy: { kind } } });
            }}
          />
          {words.proxy.options[kind]}
        </label>
      ))}
      {named !== null && !editing && (
        <p className="text-content-muted">
          {words.proxy.current(named.address)}{" "}
          {named.credentials_stored ? words.proxy.stored : words.proxy.notStored}
        </p>
      )}
      {chosen === "named" && (
        <div className="ml-6 flex flex-col gap-2">
          <Field label={words.proxy.address} help={words.proxy.addressHelp}>
            {(id, describedBy) => (
              <input
                id={id}
                aria-describedby={describedBy}
                className={field}
                value={address}
                spellCheck={false}
                autoComplete="off"
                onChange={(event) => {
                  setAddress(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label={words.proxy.exceptions} help={words.proxy.exceptionsHelp}>
            {(id, describedBy) => (
              <input
                id={id}
                aria-describedby={describedBy}
                className={field}
                value={exceptions}
                spellCheck={false}
                autoComplete="off"
                onChange={(event) => {
                  setExceptions(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label={words.proxy.user}>
            {(id) => (
              <input
                id={id}
                className={field}
                value={user}
                spellCheck={false}
                autoComplete="off"
                onChange={(event) => {
                  setUser(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label={words.proxy.password} help={words.proxy.signInHelp}>
            {(id, describedBy) => (
              <input
                id={id}
                type="password"
                aria-describedby={describedBy}
                className={field}
                value={password}
                autoComplete="new-password"
                onChange={(event) => {
                  setPassword(event.target.value);
                }}
              />
            )}
          </Field>
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              className={button}
              aria-label={words.proxy.save}
              disabled={saving.busy}
              onClick={save}
            >
              {words.save}
            </button>
          </div>
          <Outcome saving={saving} />
        </div>
      )}
      {named?.credentials_stored === true && (
        <div>
          <button
            type="button"
            className={button}
            disabled={removing.busy}
            onClick={() => {
              removing.save({ engine: { clear: ["proxy_credentials"] } });
            }}
          >
            {words.proxy.removeSignIn}
          </button>
          <Outcome saving={removing} />
        </div>
      )}
    </fieldset>
  );
}

export function ResourcesPage({
  engine,
  onChange,
  connection,
  visibility,
}: EnginePageProps & { connection: EngineConnection; visibility: Visibility }) {
  const columns = words.modeColumns;
  const notes = useId();
  return (
    <section aria-label={words.pageNames.resources} className="flex flex-col gap-5">
      <fieldset>
        <legend className="mb-1 font-semibold">{words.mode}</legend>
        {MODES.map((mode) => (
          <div key={mode} className="py-0.5">
            <label className="flex items-center gap-2">
              <input
                type="radio"
                name="mode"
                value={mode}
                aria-describedby={`${notes}-${mode}`}
                checked={engine.mode === mode}
                onChange={() => {
                  onChange({ engine: { mode } });
                }}
              />
              {words.modeOptions[mode]}
            </label>
            <p id={`${notes}-${mode}`} className="ml-6 text-xs text-content-muted">
              {words.modeNotes[mode]}
            </p>
          </div>
        ))}
      </fieldset>
      <table className="text-left">
        <caption className="mb-1 text-left font-semibold">{words.modeTable}</caption>
        <thead>
          <tr>
            <th scope="col" className="pr-3">
              {columns.mode}
            </th>
            {MODES.map((mode) => (
              <th key={mode} scope="col" className="pr-3">
                {words.modeOptions[mode]}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {(
            [
              [columns.activeDownloads, (mode) => formatCount(MODE_CEILINGS[mode].activeDownloads)],
              [
                columns.connectionsPerDownload,
                (mode) => formatCount(MODE_CEILINGS[mode].connectionsPerDownload),
              ],
              [
                columns.connectionsInAll,
                (mode) => formatCount(MODE_CEILINGS[mode].connectionsInAll),
              ],
              [columns.buffer, (mode) => formatBytes(MODE_CEILINGS[mode].bufferBytes)],
              [columns.checkpoint, (mode) => words.seconds(MODE_CEILINGS[mode].checkpointSeconds)],
              [
                columns.processor,
                (mode) => words.percentOfOne(MODE_CEILINGS[mode].processorPercent),
              ],
            ] as const satisfies readonly (readonly [string, (mode: ResourceMode) => string])[]
          ).map(([label, valueOf]) => (
            <tr key={label}>
              <th scope="row" className="pr-3 font-normal text-content-muted">
                {label}
              </th>
              {MODES.map((mode) => (
                <td key={mode} className="pr-3">
                  {valueOf(mode)}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
      <Monitor connection={connection} visibility={visibility} />
    </section>
  );
}

export function StoragePage({
  engine,
  onChange,
  change,
  connection,
  servesSnapshots,
  info,
}: EnginePageProps & {
  connection: EngineConnection;
  /** Whether the engine lists the capability `snapshots`. */
  servesSnapshots: boolean;
  /** What the engine says of itself, or `null` while it has not said it. */
  info: EngineInfo | null;
}) {
  const [days, setDays] = useState(String(engine.history.days));
  const [entries, setEntries] = useState(String(engine.history.entries));
  const saving = useSaving(change);
  return (
    <section aria-label={words.pageNames.storage} className="flex flex-col gap-5">
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1 font-semibold">{words.history.heading}</legend>
        <Field label={words.history.days}>
          {(id) => (
            <input
              id={id}
              type="number"
              min={1}
              max={LIMITS.historyDays}
              className={field}
              value={days}
              onChange={(event) => {
                setDays(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label={words.history.entries}>
          {(id) => (
            <input
              id={id}
              type="number"
              min={0}
              max={LIMITS.historyKept}
              className={field}
              value={entries}
              onChange={(event) => {
                setEntries(event.target.value);
              }}
            />
          )}
        </Field>
        <p className="text-xs text-content-muted">{words.history.note}</p>
        <div>
          <button
            type="button"
            className={button}
            aria-label={words.history.save}
            disabled={saving.busy}
            onClick={() => {
              // What is not a whole number is sent as it stands, and the engine says why not.
              saving.save({
                engine: { history: { days: Number(days), entries: Number(entries) } },
              });
            }}
          >
            {words.save}
          </button>
        </div>
        <Outcome saving={saving} />
      </fieldset>
      <div>
        <label className="flex items-center gap-2">
          <input
            type="checkbox"
            checked={engine.snapshots}
            onChange={(event) => {
              onChange({ engine: { snapshots: event.target.checked } });
            }}
          />
          {words.snapshots}
        </label>
        <p className="ml-6 text-xs text-content-muted">{words.snapshotsNote}</p>
      </div>
      <Snapshots connection={connection} served={servesSnapshots} info={info} />
    </section>
  );
}
