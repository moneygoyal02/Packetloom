import type { Capability, Settings, SettingsPatch } from "@dlm/protocol";
import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";

import type { EngineConnection } from "../bridge/engine";
import { DiagnosticsPanel } from "../components/DiagnosticsPanel";
import type { EngineStatus } from "../state/appStore";
import type { DownloadsData } from "../state/downloadsData";
import { ManualVisibility, type Visibility } from "../state/visibility";
import { strings } from "../strings";
import { BrowsersPage } from "./BrowsersPage";
import { CategoriesPage } from "./CategoriesPage";
import { MediaPage } from "./MediaPage";
import { ConnectionsPage, DownloadsPage, GeneralPage, ResourcesPage, StoragePage } from "./pages";
import { PlaylistsPage } from "./PlaylistsPage";
import { QueuesPage } from "./QueuesPage";
import { SchedulesPage } from "./SchedulesPage";

/** The pages of the settings, in the order of their tabs. */
export const PAGES = [
  "general",
  "downloads",
  "connections",
  "queues",
  "schedules",
  "categories",
  "browsers",
  "media",
  "playlists",
  "resources",
  "storage",
  "advanced",
] as const;
export type Page = (typeof PAGES)[number];

/** The visibility a dialog is given where its caller names none: a window that can be seen. */
const ALWAYS_SEEN: Visibility = new ManualVisibility(true);

/** Has the user choose a folder in the system's dialog: the folder, or `null` where none was chosen. */
export type PickFolder = (title: string, startIn?: string) => Promise<string | null>;

export interface SettingsDialogProps {
  /** The page the dialog is opened on, or `null` while it is closed. */
  shown: Page | null;
  /** The settings as the engine last confirmed them. `null` until it has answered. */
  settings: Settings | null;
  /** Why the last change of a choice was refused, if it was. */
  error: string | null;
  engine: EngineStatus;
  interfaceVersion: string;
  /** A choice was made: a button of a group of options, a box, a list. Shown once confirmed. */
  onChange(patch: SettingsPatch): void;
  /** What a page saves with its button. Rejects with the engine's reason, which the page shows. */
  change(patch: SettingsPatch): Promise<void>;
  /** The system's dialog for a folder. Left out: there is none, and the folder is typed. */
  pickFolder?: PickFolder | undefined;
  /** Asks the shell to load the page again. */
  onReload(): Promise<void>;
  /** The session with the engine, for the pages of the queues, the schedules and the categories. */
  connection: EngineConnection;
  /** The queues, the schedules and the categories, as the page holds them. */
  records: Pick<DownloadsData, "queues" | "schedules" | "categories">;
  /**
   * Whether the window can be seen, for the monitor of the Resources page, which follows the
   * engine's samples only while it can (Phase 10, subphase 10A). Left out: taken as seen.
   */
  visibility?: Visibility | undefined;
  onClose(): void;
}

/**
 * The settings, on twelve pages (docs/phase-5b-plan.md, section 4.8; docs/phase-6-plan.md,
 * section 4.8 for the queues, the schedules and the categories; docs/phase-7-plan.md, section
 * 4.9 for the browsers; docs/phase-8-plan.md, section 2.13 for the media and section 4.9 for
 * the playlists). Each page offers settings
 * that have an effect today, and every value it shows is one the engine confirmed: a choice is
 * sent at once, and what is typed is sent with the button of its group, which says what the
 * engine answered. The pages are made anew each time the dialog opens, on the page it was
 * opened on, so that nothing typed into one, a password least of all, outlives the dialog.
 */
export function SettingsDialog(props: SettingsDialogProps) {
  const { shown, onClose } = props;
  const open = shown !== null;
  const dialog = useRef<HTMLDialogElement>(null);
  const titleId = useId();

  useEffect(() => {
    const element = dialog.current;
    if (element === null) {
      return;
    }
    if (open && !element.open) {
      element.showModal();
    } else if (!open && element.open) {
      element.close();
    }
  }, [open]);

  return (
    <dialog
      ref={dialog}
      aria-labelledby={titleId}
      onClose={onClose}
      className="m-auto h-[36rem] max-h-[92vh] w-[46rem] max-w-[94vw] rounded border border-line bg-surface p-0 text-content"
    >
      <div className="flex h-full flex-col">
        <h2 id={titleId} className="px-5 pt-4 text-lg font-semibold">
          {strings.settings.title}
        </h2>
        {shown !== null && <Pages {...props} first={shown} />}
        <div className="flex justify-end border-t border-line px-5 py-3">
          <button
            type="button"
            className="rounded border border-line px-3 py-1"
            onClick={() => dialog.current?.close()}
          >
            {strings.settings.close}
          </button>
        </div>
      </div>
    </dialog>
  );
}

/** The tabs and the page that is chosen. */
function Pages(props: SettingsDialogProps & { first: Page }) {
  const [page, setPage] = useState<Page>(props.first);
  const tabs = useRef<Partial<Record<Page, HTMLButtonElement | null>>>({});
  const prefix = useId();

  /** The keys of a list of tabs: the arrows, Home and End move to a tab and show its page. */
  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    const at = PAGES.indexOf(page);
    const to: Record<string, number> = {
      ArrowDown: at + 1,
      ArrowRight: at + 1,
      ArrowUp: at - 1,
      ArrowLeft: at - 1,
      Home: 0,
      End: PAGES.length - 1,
    };
    const next = to[event.key];
    if (next === undefined) {
      return;
    }
    event.preventDefault();
    const chosen = PAGES[(next + PAGES.length) % PAGES.length] ?? "general";
    setPage(chosen);
    tabs.current[chosen]?.focus();
  };

  return (
    <div className="flex min-h-0 flex-1">
      <div
        role="tablist"
        aria-label={strings.settings.pages}
        aria-orientation="vertical"
        className="flex w-40 shrink-0 flex-col gap-1 border-r border-line p-2"
      >
        {PAGES.map((name) => (
          <button
            key={name}
            ref={(element) => {
              tabs.current[name] = element;
            }}
            type="button"
            role="tab"
            id={`${prefix}-tab-${name}`}
            aria-selected={page === name}
            aria-controls={`${prefix}-page-${name}`}
            tabIndex={page === name ? 0 : -1}
            className="rounded px-2 py-1 text-left aria-selected:bg-surface-muted aria-selected:font-semibold"
            onKeyDown={onKeyDown}
            onClick={() => {
              setPage(name);
            }}
          >
            {strings.settings.pageNames[name]}
          </button>
        ))}
      </div>
      <div
        role="tabpanel"
        id={`${prefix}-page-${page}`}
        aria-labelledby={`${prefix}-tab-${page}`}
        className="min-h-0 flex-1 overflow-auto p-5"
      >
        <PageBody page={page} {...props} />
      </div>
    </div>
  );
}

function PageBody({ page, ...props }: SettingsDialogProps & { page: Page }) {
  const {
    settings,
    error,
    engine,
    interfaceVersion,
    onChange,
    change,
    pickFolder,
    onReload,
    connection,
    records,
  } = props;
  if (page === "advanced") {
    return (
      <DiagnosticsPanel engine={engine} interfaceVersion={interfaceVersion} onReload={onReload} />
    );
  }
  /** Whether the engine lists a capability: a page of what it does not serve says so. */
  const serves = (capability: Capability) =>
    engine.phase === "connected" && engine.info.capabilities.includes(capability);
  if (page === "queues") {
    return <QueuesPage connection={connection} queues={records.queues} served={serves("queues")} />;
  }
  if (page === "schedules") {
    return (
      <SchedulesPage
        connection={connection}
        schedules={records.schedules}
        queues={records.queues}
        served={serves("scheduler")}
      />
    );
  }
  if (page === "categories") {
    return (
      <CategoriesPage
        connection={connection}
        categories={records.categories}
        served={serves("categories")}
        pickFolder={pickFolder}
      />
    );
  }
  if (settings === null) {
    return <p className="text-content-muted">{strings.settings.loading}</p>;
  }
  const failure =
    error === null ? null : (
      <p role="alert" className="mt-4 text-danger">
        {strings.settings.saveFailed(error)}
      </p>
    );
  if (page === "browsers") {
    return (
      <>
        <BrowsersPage
          connection={connection}
          browser={settings.browser}
          served={serves("browser")}
          onChange={onChange}
          change={change}
        />
        {failure}
      </>
    );
  }
  if (page === "media") {
    const proxy = settings.engine?.proxy;
    return (
      <>
        <MediaPage
          connection={connection}
          media={settings.media}
          served={serves("tools")}
          proxySignedIn={proxy?.kind === "named" && proxy.credentials_stored}
          onChange={onChange}
        />
        {failure}
      </>
    );
  }
  if (page === "playlists") {
    return (
      <>
        <PlaylistsPage
          connection={connection}
          media={settings.media}
          served={serves("media")}
          onChange={onChange}
        />
        {failure}
      </>
    );
  }
  if (page === "general") {
    return (
      <>
        <GeneralPage settings={settings} onChange={onChange} />
        {failure}
      </>
    );
  }
  const ofTheEngine = settings.engine;
  if (ofTheEngine === undefined) {
    return <p className="text-content-muted">{strings.settings.noEngine}</p>;
  }
  const shared = { engine: ofTheEngine, onChange, change };
  return (
    <>
      {page === "downloads" && <DownloadsPage {...shared} pickFolder={pickFolder} />}
      {page === "connections" && <ConnectionsPage {...shared} servesLimits={serves("limits")} />}
      {page === "resources" && (
        <ResourcesPage
          {...shared}
          connection={props.connection}
          visibility={props.visibility ?? ALWAYS_SEEN}
        />
      )}
      {page === "storage" && (
        <StoragePage
          {...shared}
          connection={connection}
          servesSnapshots={serves("snapshots")}
          info={engine.phase === "connected" ? engine.info : null}
        />
      )}
      {failure}
    </>
  );
}
