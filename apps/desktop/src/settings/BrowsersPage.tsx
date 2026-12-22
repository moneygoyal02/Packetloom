import type {
  BrowserName,
  BrowserRules,
  BrowserSettings,
  BrowsersResult,
  SettingsPatch,
} from "@dlm/protocol";
import { useEffect, useId, useState } from "react";

import type { EngineConnection } from "../bridge/engine";
import { formatBytes } from "../state/format";
import { strings } from "../strings";
import { button, Field, field, Outcome, useSaving } from "./pages";
import { wordsOf } from "./records";

const words = strings.settings.browsers;
const MIB = 1024 * 1024;

/**
 * The rules as the engine sends them, with what it leaves out put back: a rule that holds its
 * default is not written on the wire (an empty list, a switch that is off), whatever the type
 * says of it.
 */
export function rulesOf(rules: Partial<BrowserRules> | undefined): BrowserRules {
  return {
    file_types: rules?.file_types ?? [],
    excluded_sites: rules?.excluded_sites ?? [],
    private_windows: rules?.private_windows === true,
    local_network: rules?.local_network === true,
    ...(rules?.min_size === undefined ? {} : { min_size: rules.min_size }),
  };
}

/** A size in bytes as the field shows it: in MiB, with no more than two places. */
function mebibytesOf(size: number | undefined): string {
  return size === undefined ? "" : String(Number((size / MIB).toFixed(2)));
}

/** The name of a browser as the page says it. */
export function browserName(browser: BrowserName): string {
  return words.names[browser];
}

export interface BrowsersPageProps {
  connection: EngineConnection;
  /** The settings of the browser as the engine confirmed them; left out by an engine that serves no browser. */
  browser: BrowserSettings | undefined;
  /** Whether the engine lists the capability `browser`. */
  served: boolean;
  /** A choice was made: a box. Sent at once. */
  onChange(patch: SettingsPatch): void;
  /** What the rules save with their button. */
  change(patch: SettingsPatch): Promise<void>;
}

/**
 * The page of the browsers (Phase 7, subphase 7F; docs/phase-7-plan.md, sections 4.9 and 16):
 * whether downloads a browser begins are taken over, the rules they are held to, and with which
 * browsers of this computer the bridge is registered, each with its button. What a browser is
 * told is written by the engine, in the user's own settings and folders; the page asks it and
 * shows what it answered.
 */
export function BrowsersPage({ connection, browser, served, onChange, change }: BrowsersPageProps) {
  if (!served || browser === undefined) {
    return (
      <section aria-label={strings.settings.pageNames.browsers}>
        <p className="text-content-muted">{words.notServed}</p>
      </section>
    );
  }
  const rules = rulesOf(browser.rules);
  /** The rules with one switch changed, sent at once: the rules are replaced as a whole. */
  const withSwitch = (part: Pick<Partial<BrowserRules>, "private_windows" | "local_network">) => {
    onChange({ browser: { rules: { ...rules, ...part } } });
  };
  return (
    <section aria-label={strings.settings.pageNames.browsers} className="flex flex-col gap-5">
      <p className="text-xs text-content-muted">{words.intro}</p>
      <div>
        <label className="flex items-center gap-2">
          <input
            type="checkbox"
            checked={browser.enabled}
            onChange={(event) => {
              onChange({ browser: { enabled: event.target.checked } });
            }}
          />
          {words.capture}
        </label>
        <p className="ml-6 text-xs text-content-muted">{words.captureNote}</p>
      </div>
      <Rules rules={rules} change={change} />
      <div className="flex flex-col gap-2">
        <Switch
          label={words.privateWindows}
          note={words.privateWindowsNote}
          checked={rules.private_windows}
          onChange={(checked) => {
            withSwitch({ private_windows: checked });
          }}
        />
        <Switch
          label={words.localNetwork}
          note={words.localNetworkNote}
          checked={rules.local_network}
          onChange={(checked) => {
            withSwitch({ local_network: checked });
          }}
        />
      </div>
      <Registration connection={connection} />
    </section>
  );
}

function Switch({
  label,
  note,
  checked,
  onChange,
}: {
  label: string;
  note: string;
  checked: boolean;
  onChange(checked: boolean): void;
}) {
  const noteId = useId();
  return (
    <div>
      <label className="flex items-center gap-2">
        <input
          type="checkbox"
          checked={checked}
          aria-describedby={noteId}
          onChange={(event) => {
            onChange(event.target.checked);
          }}
        />
        {label}
      </label>
      <p id={noteId} className="ml-6 text-xs text-content-muted">
        {note}
      </p>
    </div>
  );
}

/** The rules that are typed: the endings, the least size and the sites, saved with one button. */
function Rules({
  rules,
  change,
}: {
  rules: BrowserRules;
  change(patch: SettingsPatch): Promise<void>;
}) {
  const [fileTypes, setFileTypes] = useState(rules.file_types.join(" "));
  const [minSize, setMinSize] = useState(mebibytesOf(rules.min_size));
  const [sites, setSites] = useState(rules.excluded_sites.join(" "));
  const saving = useSaving(change);
  return (
    <fieldset className="flex flex-col gap-3">
      <legend className="mb-1 font-semibold">{words.rulesHeading}</legend>
      {rules.min_size !== undefined && (
        <p className="text-content-muted">{words.minSizeNow(formatBytes(rules.min_size))}</p>
      )}
      <Field label={words.fileTypes} help={words.fileTypesNote}>
        {(id, describedBy) => (
          <input
            id={id}
            aria-describedby={describedBy}
            className={field}
            value={fileTypes}
            spellCheck={false}
            onChange={(event) => {
              setFileTypes(event.target.value);
            }}
          />
        )}
      </Field>
      <Field label={words.minSize} help={words.minSizeNote}>
        {(id, describedBy) => (
          <input
            id={id}
            aria-describedby={describedBy}
            className="w-32 rounded border border-line bg-surface px-2 py-1"
            inputMode="decimal"
            value={minSize}
            onChange={(event) => {
              setMinSize(event.target.value);
            }}
          />
        )}
      </Field>
      <Field label={words.sites} help={words.sitesNote}>
        {(id, describedBy) => (
          <input
            id={id}
            aria-describedby={describedBy}
            className={field}
            value={sites}
            spellCheck={false}
            onChange={(event) => {
              setSites(event.target.value);
            }}
          />
        )}
      </Field>
      <div>
        <button
          type="button"
          className={button}
          disabled={saving.busy}
          onClick={() => {
            const typedSize = minSize.trim().replace(",", ".");
            const mebibytes = typedSize === "" ? null : Number(typedSize);
            if (mebibytes !== null && (!Number.isFinite(mebibytes) || mebibytes < 0)) {
              saving.refuse(words.minSizeWrong);
              return;
            }
            const next: BrowserRules = {
              ...rules,
              // An ending is written without its dot, and once; what else is wrong the engine says.
              file_types: wordsOf(fileTypes.toLowerCase().replace(/(^|\s)\.+/gu, "$1")),
              excluded_sites: wordsOf(sites.toLowerCase()),
            };
            delete next.min_size;
            if (mebibytes !== null) {
              next.min_size = Math.round(mebibytes * MIB);
            }
            saving.save({ browser: { rules: next } });
          }}
        >
          {words.saveRules}
        </button>
        <Outcome saving={saving} />
      </div>
    </fieldset>
  );
}

type Reading =
  | { readonly phase: "reading" }
  | { readonly phase: "ready"; readonly result: BrowsersResult }
  | { readonly phase: "failed"; readonly failure: string };

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * The browsers of this computer, as the engine finds them, each with whether the bridge is
 * registered with it and the button that registers or removes. Read when the page is shown.
 */
function Registration({ connection }: { connection: EngineConnection }) {
  const [reading, setReading] = useState<Reading>({ phase: "reading" });
  const [busy, setBusy] = useState<BrowserName | null>(null);
  const [said, setSaid] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const headingId = useId();

  useEffect(() => {
    let live = true;
    connection.call("browsers.list").then(
      (result) => {
        if (live) setReading({ phase: "ready", result });
      },
      (error: unknown) => {
        if (live) setReading({ phase: "failed", failure: messageOf(error) });
      },
    );
    return () => {
      live = false;
    };
  }, [connection]);

  const act = (name: BrowserName, register: boolean) => {
    const label = browserName(name);
    setBusy(name);
    setProblem(null);
    setSaid(register ? words.registering(label) : words.unregistering(label));
    const asked = register
      ? connection.call("browsers.register", { browser: name })
      : connection.call("browsers.unregister", { browser: name });
    asked.then(
      (result) => {
        setReading({ phase: "ready", result });
        setBusy(null);
        setSaid(register ? words.nowRegistered(label) : words.nowUnregistered(label));
      },
      (error: unknown) => {
        setBusy(null);
        setSaid("");
        setProblem(words.refused(label, messageOf(error)));
      },
    );
  };

  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-2">
      <h3 id={headingId} className="font-semibold">
        {words.registration}
      </h3>
      {reading.phase === "reading" && <p className="text-content-muted">{words.reading}</p>}
      {reading.phase === "failed" && (
        <p role="alert" className="text-danger">
          {words.notRead(reading.failure)}
        </p>
      )}
      {reading.phase === "ready" && <Stand result={reading.result} busy={busy} act={act} />}
      <p role="status" className="text-content-muted">
        {said}
      </p>
      {problem !== null && (
        <p role="alert" className="text-danger">
          {problem}
        </p>
      )}
    </section>
  );
}

function Stand({
  result,
  busy,
  act,
}: {
  result: BrowsersResult;
  busy: BrowserName | null;
  act(name: BrowserName, register: boolean): void;
}) {
  const { bridge } = result;
  if (bridge === undefined) {
    return <p className="text-content-muted">{words.bridgeNone}</p>;
  }
  return (
    <>
      {result.bridge_found ? (
        <p className="text-xs text-content-muted">{words.bridge(bridge)}</p>
      ) : (
        <p role="alert" className="text-danger">
          {words.bridgeMissing(bridge)}
        </p>
      )}
      {result.browsers.map((one) => {
        const label = browserName(one.browser);
        // One sentence in one text, for a screen reader and for the end-to-end script.
        // Registered but not found: on Windows Chrome's group where only Brave is installed,
        // or Brave's where only Chrome is, since the two read one key.
        const state = one.registered
          ? one.installed
            ? words.registered
            : words.registeredNotFound
          : one.other !== undefined
            ? words.other(one.other)
            : one.installed
              ? words.notRegistered
              : words.notFound;
        const canRegister = result.bridge_found && one.installed && !one.registered;
        const canRemove = one.registered || one.other !== undefined;
        return (
          <fieldset
            key={one.browser}
            className="flex flex-col gap-1 rounded border border-line p-2"
          >
            <legend className="px-1 font-semibold">{label}</legend>
            <p>{state}</p>
            {(one.browser === "brave" || one.browser === "chrome") && (
              <p className="text-xs text-content-muted">{words.braveShares}</p>
            )}
            {(canRegister || canRemove) && (
              <div className="flex flex-wrap gap-2">
                {canRegister && (
                  <button
                    type="button"
                    className={button}
                    aria-label={words.register(label)}
                    disabled={busy !== null}
                    onClick={() => {
                      act(one.browser, true);
                    }}
                  >
                    {words.registerShort}
                  </button>
                )}
                {canRemove && (
                  <button
                    type="button"
                    className={button}
                    aria-label={words.unregister(label)}
                    disabled={busy !== null}
                    onClick={() => {
                      act(one.browser, false);
                    }}
                  >
                    {words.unregisterShort}
                  </button>
                )}
              </div>
            )}
          </fieldset>
        );
      })}
      <p className="text-xs text-content-muted">
        {result.extensions === undefined
          ? words.extensionsNone
          : words.extensions(result.extensions)}
      </p>
    </>
  );
}
