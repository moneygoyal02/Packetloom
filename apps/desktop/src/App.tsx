import type { DownloadSummary, EventMap, MediaOffered, UrlsOffered } from "@dlm/protocol";
import { useEffect, useMemo, useRef, useState } from "react";
import { useStore } from "zustand";

import { AddDialog, type AddingContext, type OneAddress } from "./add/AddDialog";
import { AddManyDialog, type ManyAddresses } from "./add/AddManyDialog";
import { createClipboard, type Clipboard } from "./bridge/clipboard";
import type { EngineConnection } from "./bridge/engine";
import {
  droppedText,
  holdsFiles,
  holdsSomethingToRead,
  pastedText,
  showAsTaken,
  type HandedOver,
} from "./bridge/handedOver";
import { QuitDialog } from "./components/QuitDialog";
import type { QuitQuestion, ShellBridge } from "./bridge/shell";
import { StatusBar, type LimitInForce, type LimitRequest } from "./components/StatusBar";
import { shownColumns, withMediaColumns } from "./list/columns";
import { DownloadsView } from "./list/DownloadsView";
import { GroupsNav } from "./list/GroupsNav";
import { SearchField } from "./list/SearchField";
import {
  MediaDialog,
  type MediaContext,
  type MediaOpening,
  type OfferedMedia,
} from "./media/MediaDialog";
import { browserName } from "./settings/BrowsersPage";
import { SettingsDialog, type Page } from "./settings/SettingsDialog";
import { MOST_ADDRESSES, readAddresses } from "./state/addresses";
import type { AppStore } from "./state/appStore";
import type { DownloadsData } from "./state/downloadsData";
import { formatCount } from "./state/format";
import { isMediaView } from "./state/media";
import { nameOf } from "./state/names";
import { strings } from "./strings";
import { useAppliedTheme } from "./theme";

/** The dialog that adds, where one is open, and what it was opened with. */
type Adding =
  | ({ readonly kind: "one" } & OneAddress)
  | ({ readonly kind: "many" } & ManyAddresses)
  // The Media dialog (Phase 8, subphase 8D).
  | ({ readonly kind: "media" } & MediaOpening);

/** A dialog as it is open: with the ticket of its opening. */
type Opened = Adding & { readonly ticket: number };

function addressesOf(count: number): string {
  return strings.counted.addresses(count, formatCount(count));
}

/**
 * The dialog for what was handed to the window by a paste or a drop: the one for one address
 * where it holds one, the one for many where it holds several, and the one for one address,
 * empty and saying so, where it holds none. Nothing is added by this.
 */
function dialogFor(handed: HandedOver, how: "pasted" | "dropped"): Adding {
  const read = readAddresses(handed.text);
  const notes =
    handed.notRead.length > 0 ? [strings.add.filesNotRead(handed.notRead.join(", "))] : [];
  const [only] = read.addresses;
  if (only === undefined) {
    const nothing = how === "pasted" ? strings.add.nothingPasted : strings.add.nothingDropped;
    return { kind: "one", address: "", note: [nothing, ...notes].join(" ") };
  }
  if (read.addresses.length === 1) {
    return { kind: "one", address: only, note: notes.length > 0 ? notes.join(" ") : null };
  }
  if (read.repeated > 0) {
    notes.push(strings.addMany.repeated(addressesOf(read.repeated)));
  }
  if (read.beyond > 0) {
    notes.push(strings.addMany.beyond(addressesOf(read.beyond), formatCount(MOST_ADDRESSES)));
  }
  return {
    kind: "many",
    text: `${read.addresses.join("\n")}\n`,
    note: notes.length > 0 ? notes.join(" ") : null,
  };
}

/**
 * The dialog for many addresses with the links one browser or several offered through their
 * menus (Phase 7, subphase 7F; docs/api.md, section 1.19): each address once, the first thousand,
 * and a note that says who offered them. Nothing is added by this.
 */
function dialogForOffers(offers: readonly UrlsOffered[]): Adding {
  const read = readAddresses(offers.flatMap((offer) => offer.urls).join("\n"));
  const browsers = [...new Set(offers.map((offer) => browserName(offer.browser)))].join(", ");
  const count = read.addresses.length;
  const notes = [
    strings.addMany.offered(browsers, strings.counted.links(count, formatCount(count))),
  ];
  if (read.repeated > 0) {
    notes.push(strings.addMany.repeated(addressesOf(read.repeated)));
  }
  if (read.beyond > 0) {
    notes.push(strings.addMany.beyond(addressesOf(read.beyond), formatCount(MOST_ADDRESSES)));
  }
  return { kind: "many", text: `${read.addresses.join("\n")}\n`, note: notes.join(" ") };
}

/**
 * The Media dialog for the media of a page a browser offered from the popup of its extension
 * (Phase 8, subphase 8G; docs/phase-8-plan.md, section 4.10): the page in the field, to be
 * looked up, and the addresses of its media elements listed, each once, to be added as plain
 * downloads. The protocol's optional title is not shown: the extension sends none (D150).
 * Nothing is added by this.
 */
function dialogForMedia(offer: MediaOffered): Adding {
  return {
    kind: "media",
    address: offer.page,
    offered: {
      browser: browserName(offer.browser),
      urls: [...new Set(offer.urls)],
    },
  };
}

/**
 * The dialog for many addresses with the addresses of media the Media dialog listed, at the
 * user's word to add them as plain downloads.
 */
function dialogForOfferedMedia(offered: OfferedMedia): Adding {
  const count = offered.urls.length;
  return {
    kind: "many",
    text: `${offered.urls.join("\n")}\n`,
    note: strings.addMany.offeredMedia(offered.browser, addressesOf(count)),
  };
}

/** Whether something is typed into what an event happened in: a field takes its own pastes. */
function isAField(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLInputElement ||
    target instanceof HTMLTextAreaElement ||
    target instanceof HTMLSelectElement ||
    (target instanceof HTMLElement && target.isContentEditable)
  );
}

export interface AppProps {
  store: AppStore;
  /** What the page holds of the downloads. It is started here, once the engine has answered. */
  downloads: DownloadsData;
  /** The session with the engine, for the dialogs that add: they ask it and are answered. */
  connection: EngineConnection;
  shell: Pick<ShellBridge, "frontendReady" | "reload" | "pickFolder"> &
    Partial<Pick<ShellBridge, "openItem" | "subscribeQuit" | "answerQuit">>;
  interfaceVersion: string;
  /** The clipboard an address is copied to. Left out: the one the document offers. */
  clipboard?: Clipboard;
  /** How high the list is, in pixels, where it is told and not measured: a test has no layout. */
  listHeight?: number;
}

/**
 * The window's interface: the downloads on record as a list, with the groups of their states
 * beside it, a search above it and the commands for what is selected; the dialogs that add one
 * download or many; the settings on their six pages, the last of them with the diagnostics; and in the
 * status bar how many downloads are at work, their rate, and the mode of the engine. The
 * details panel answers downloads waiting for the user.
 *
 * **A paste into the window, or a drop on it, opens the dialog that adds** with what it held
 * (docs/phase-5b-plan.md, section 4.5). Nothing is added by a paste or a drop itself, and the
 * clipboard is read at no other time: the page is handed the text of the one paste the user
 * makes.
 */
export function App({
  store,
  downloads,
  connection,
  shell,
  interfaceVersion,
  clipboard,
  listHeight,
}: AppProps) {
  const engine = useStore(store, (state) => state.engine);
  const settings = useStore(store, (state) => state.settings);
  const settingsError = useStore(store, (state) => state.settingsError);
  const group = useStore(downloads.list.window, (state) => state.query.group);
  const shownQueue = useStore(downloads.list.window, (state) => state.query.queue);
  const shownCategory = useStore(downloads.list.window, (state) => state.query.category);
  const counts = useStore(downloads.counts.state, (state) => state.counts);
  const queues = useStore(downloads.queues.state);
  const categories = useStore(downloads.categories.state);
  const schedules = useStore(downloads.schedules.state, (state) => state.rows);
  const [question, setQuestion] = useState<QuitQuestion | null>(null);
  const [canOpen, setCanOpen] = useState(false);
  useEffect(() => {
    let live = true;
    void shell
      .subscribeQuit?.((value) => {
        if (live) setQuestion(value);
      })
      .then(
        (supported) => {
          if (live) setCanOpen(supported);
        },
        () => {
          if (live) setCanOpen(false);
        },
      );
    return () => {
      live = false;
    };
  }, [shell]);
  /** The page of the settings that is shown, or `null` while the dialog is closed. */
  const [settingsPage, setSettingsPage] = useState<Page | null>(null);
  const [adding, setAddingState] = useState<Opened | null>(null);
  /**
   * Each opening of a dialog has a ticket of its own, which keys the dialog's element: a dialog
   * opened in the place of one that is open, or of one that has just closed, is made anew, and
   * begins with what it was opened with (two dialogs of one kind in a row would otherwise share
   * their element, closed, and their fields).
   */
  const tickets = useRef(0);
  const setAdding = (next: Adding | null) => {
    tickets.current += 1;
    setAddingState(next === null ? null : { ...next, ticket: tickets.current });
  };
  /**
   * Links a browser offered while a dialog that adds was open: they wait for it to close, and
   * open the dialog for many addresses then. Whether a dialog is open is kept beside, for the
   * listener of the engine's event, which is made once.
   */
  const offersWaiting = useRef<UrlsOffered[]>([]);
  /**
   * The media of a page a browser offered while a dialog that adds was open (subphase 8G): the
   * newest offer waits, since each is the user's latest click, and opens the Media dialog once
   * the links that waited, if any, have had theirs.
   */
  const mediaWaiting = useRef<MediaOffered | null>(null);
  const aDialogAdds = useRef(false);
  useEffect(() => {
    aDialogAdds.current = adding !== null;
  }, [adding]);
  /** The dialog that adds is closed: links that waited open the next one, then media. */
  const closeAdding = () => {
    const waiting = offersWaiting.current.splice(0);
    if (waiting.length > 0) {
      aDialogAdds.current = true;
      setAdding(dialogForOffers(waiting));
      return;
    }
    const media = mediaWaiting.current;
    mediaWaiting.current = null;
    aDialogAdds.current = media !== null;
    setAdding(media === null ? null : dialogForMedia(media));
  };
  // Downloads are added through an engine that runs downloads, once it has answered.
  const info = engine.phase === "connected" ? engine.info : null;
  const canAdd = info?.capabilities.includes("downloads") === true;
  const hasLimits = info?.capabilities.includes("limits") === true;
  const takesFromBrowsers = info?.capabilities.includes("browser") === true;
  const servesMedia = info?.capabilities.includes("media") === true;
  // Which columns are shown, in which order and how wide, is what the interface remembers; a
  // column it has not remembered stands where the page places it. The list of the category
  // Video or Audio shows the columns of the media beside them (Phase 8, subphase 8D).
  const remembered = settings?.interface?.columns;
  const mediaView = isMediaView(shownCategory, categories.rows);
  const columns = useMemo(
    () => (mediaView ? withMediaColumns(shownColumns(remembered)) : shownColumns(remembered)),
    [remembered, mediaView],
  );
  const theClipboard = useMemo(() => clipboard ?? createClipboard(), [clipboard]);

  useEffect(() => {
    void store
      .getState()
      .start()
      .then(() => {
        // What the interface remembers of the sort is put to the list before the list is read,
        // so that it is read once.
        const sorted = store.getState().settings?.interface;
        if (sorted !== undefined) {
          downloads.list.setQuery({
            ...(sorted.sort === undefined ? {} : { sort: sorted.sort }),
            ...(sorted.order === undefined ? {} : { order: sorted.order }),
          });
        }
        // The downloads are followed from here on, while the page can be seen. Where the
        // engine cannot be followed, the list says so for itself.
        void downloads.start();
        return shell.frontendReady();
      })
      .catch(() => {
        // The shell only records timing; the interface works without it.
      });
  }, [store, downloads, shell]);

  useEffect(() => {
    if (!canAdd) {
      return undefined;
    }
    /** A dialog is open: what is pasted or dropped meanwhile is for it, or for nobody. */
    const aDialogIsOpen = () => document.querySelector("dialog[open]") !== null;
    const onPaste = (event: ClipboardEvent) => {
      if (aDialogIsOpen() || isAField(event.target)) {
        return;
      }
      event.preventDefault();
      setAdding(dialogFor({ text: pastedText(event), notRead: [] }, "pasted"));
    };
    /** Whether a drag is the page's to take: files anywhere, a text where no field takes it. */
    const isForThePage = (event: DragEvent) =>
      holdsFiles(event) || (holdsSomethingToRead(event) && !isAField(event.target));
    const onDragOver = (event: DragEvent) => {
      if (!isForThePage(event)) {
        return;
      }
      // Taken from the WebView, which would go to a file that is dropped on it.
      event.preventDefault();
      showAsTaken(event, !aDialogIsOpen());
    };
    const onDrop = (event: DragEvent) => {
      if (!isForThePage(event)) {
        return;
      }
      event.preventDefault();
      if (aDialogIsOpen()) {
        return;
      }
      void droppedText(event).then((handed) => {
        setAdding(dialogFor(handed, "dropped"));
      });
    };
    document.addEventListener("paste", onPaste);
    document.addEventListener("dragover", onDragOver);
    document.addEventListener("drop", onDrop);
    return () => {
      document.removeEventListener("paste", onPaste);
      document.removeEventListener("dragover", onDragOver);
      document.removeEventListener("drop", onDrop);
    };
  }, [canAdd]);

  // The links a browser offers through its menu (Phase 7, subphase 7F), and the media of a page
  // it offers from the popup of its extension (Phase 8, subphase 8G): followed for as long as
  // the window can add, whether it is seen or not; the shell brings the window to the front
  // when they come. Until a window follows them, the engine tells the browser that none does.
  // The two are the whole of the topic `browser`, and the one topic followed while the window
  // is hidden (docs/roadmap.md, D129): nothing of the progress or of the records comes with it.
  useEffect(() => {
    if (!canAdd || !takesFromBrowsers) {
      return undefined;
    }
    let live = true;
    const stops: (() => void)[] = [];
    const follow = <Name extends "browser.urls_offered" | "browser.media_offered">(
      name: Name,
      listener: (offer: EventMap[Name]) => void,
    ) => {
      connection.on(name, listener).then(
        (remove) => {
          if (live) {
            stops.push(remove);
          } else {
            remove();
          }
        },
        () => {
          // An engine that cannot be followed is said by the list; the links stay with the
          // browser, which is told that no window takes them.
        },
      );
    };
    follow("browser.urls_offered", (offer) => {
      if (aDialogAdds.current) {
        offersWaiting.current.push(offer);
        return;
      }
      aDialogAdds.current = true;
      setAdding(dialogForOffers([offer]));
    });
    follow("browser.media_offered", (offer) => {
      if (aDialogAdds.current) {
        mediaWaiting.current = offer;
        return;
      }
      aDialogAdds.current = true;
      setAdding(dialogForMedia(offer));
    });
    return () => {
      live = false;
      for (const stop of stops) {
        stop();
      }
    };
  }, [connection, canAdd, takesFromBrowsers]);

  useAppliedTheme(settings?.general.theme ?? "system");

  // The mode is a setting of the engine, and every change of it arrives with the settings.
  const mode =
    settings?.engine?.mode ?? (engine.phase === "connected" ? engine.info.mode : undefined);
  // The limit in force: what a schedule holds in the place of the settings, else the user's own
  // (docs/phase-6-plan.md, section 4.8). Said only by a page of an engine that serves limits.
  const held = settings?.in_force;
  const limit: LimitInForce | null | undefined = !hasLimits
    ? undefined
    : held?.speed_limit !== undefined
      ? {
          rate: held.speed_limit,
          heldBy:
            schedules.find((one) => one.id === held.schedule)?.name ?? formatCount(held.schedule),
        }
      : settings?.engine?.speed_limit !== undefined
        ? { rate: settings.engine.speed_limit, heldBy: null }
        : null;
  const onLimit = async (request: LimitRequest) => {
    switch (request.kind) {
      case "off":
        // Remembered and taken away in one write: the button can put it back.
        await store.getState().changeSettings({
          interface: { limit_last: request.rate },
          engine: { clear: ["speed_limit"] },
        });
        break;
      case "on":
        await store.getState().changeSettings({ engine: { speed_limit: request.rate } });
        break;
      case "set":
        setSettingsPage("connections");
        break;
    }
  };

  /** Downloads were put on record: they are shown in the list, and it is said. */
  const added = (rows: readonly DownloadSummary[]) => {
    const [first] = rows;
    if (first === undefined) {
      return;
    }
    downloads.makeRoomFor(rows);
    downloads.announcer.say(
      rows.length === 1
        ? strings.add.added(nameOf(first))
        : strings.addMany.added(strings.counted.downloads(rows.length, formatCount(rows.length))),
    );
  };
  const context: AddingContext = {
    connection,
    settings,
    info,
    pickFolder: (title, startIn) => shell.pickFolder(title, startIn),
    rememberFolder: (folder) =>
      store.getState().changeSettings({ engine: { download_folder: folder } }),
    records: downloads,
  };
  const mediaContext: MediaContext = {
    ...context,
    acknowledge: () => store.getState().changeSettings({ media: { acknowledged: true } }),
    openMediaPage: () => {
      closeAdding();
      setSettingsPage("media");
    },
    openPlaylistsPage: () => {
      closeAdding();
      setSettingsPage("playlists");
    },
    addAsPlainDownloads: (offered) => {
      // From the Media dialog to the dialog for many addresses, with them: the user adds them
      // there, or not. The one dialog is replaced by the other, under a ticket of its own, and
      // a dialog adds throughout, so that an offer of the browser's meanwhile waits.
      aDialogAdds.current = true;
      setAdding(dialogForOfferedMedia(offered));
    },
  };

  return (
    <div className="flex h-full flex-col bg-surface text-content">
      <header className="flex items-center gap-3 border-b border-line px-3 py-2">
        <h1 className="text-base font-semibold">{strings.views.downloads}</h1>
        {canAdd && (
          <div className="flex items-center gap-2">
            <button
              type="button"
              className="rounded border border-line px-3 py-1 font-semibold"
              onClick={() => {
                setAdding({ kind: "one", address: "", note: null });
              }}
            >
              {strings.toolbar.add}
            </button>
            <button
              type="button"
              className="rounded border border-line px-3 py-1"
              onClick={() => {
                setAdding({ kind: "many", text: "", note: null });
              }}
            >
              {strings.toolbar.addMany}
            </button>
            {servesMedia && (
              <button
                type="button"
                className="rounded border border-line px-3 py-1"
                onClick={() => {
                  setAdding({ kind: "media", address: "" });
                }}
              >
                {strings.toolbar.addMedia}
              </button>
            )}
          </div>
        )}
        <div className="ml-auto flex items-center gap-2">
          <SearchField list={downloads.list} />
          <button
            type="button"
            className="rounded border border-line px-3 py-1"
            onClick={() => {
              setSettingsPage("general");
            }}
          >
            {strings.toolbar.settings}
          </button>
        </div>
      </header>

      <div className="flex min-h-0 flex-1">
        <nav
          aria-label={strings.views.label}
          className="w-48 shrink-0 overflow-auto border-r border-line p-2"
        >
          <GroupsNav
            counts={counts}
            shown={shownQueue === null ? group : null}
            onChoose={(chosen) => {
              downloads.list.setQuery({ group: chosen, queue: null });
            }}
            queues={queues}
            shownQueue={shownQueue}
            onChooseQueue={(id) => {
              // The list of a queue holds every state, in the queue's order.
              downloads.list.setQuery({ group: "all", queue: id });
            }}
            queuesShown={settings?.interface?.groups !== false}
            onShowQueues={(shown) => {
              void store.getState().updateSettings({ interface: { groups: shown } });
            }}
            categories={categories}
            category={shownCategory}
            onChooseCategory={(id) => {
              downloads.list.setQuery({ category: id });
            }}
          />
        </nav>

        <main className="flex min-h-0 min-w-0 flex-1 flex-col">
          <DownloadsView
            downloads={downloads}
            pickFolder={context.pickFolder}
            openItem={canOpen ? shell.openItem : undefined}
            columns={columns}
            clipboard={theClipboard}
            {...(listHeight === undefined ? {} : { tableHeight: listHeight })}
          />
        </main>
      </div>

      <StatusBar
        engine={engine}
        mode={mode}
        counts={downloads.counts}
        progress={downloads.progress}
        limit={limit}
        limitLast={settings?.interface?.limit_last}
        onLimit={onLimit}
      />

      <AddDialog
        key={adding?.kind === "one" ? adding.ticket : "closed"}
        {...context}
        opened={adding?.kind === "one" ? adding : null}
        onAdded={(row) => {
          closeAdding();
          added([row]);
        }}
        onShow={(row) => {
          closeAdding();
          downloads.show(row);
        }}
        onClose={closeAdding}
      />
      <AddManyDialog
        key={adding?.kind === "many" ? adding.ticket : "closed"}
        {...context}
        opened={adding?.kind === "many" ? adding : null}
        onAdded={added}
        onClose={closeAdding}
      />
      <MediaDialog
        key={adding?.kind === "media" ? adding.ticket : "closed"}
        {...mediaContext}
        opened={adding?.kind === "media" ? adding : null}
        onAdded={(row) => {
          closeAdding();
          added([row]);
        }}
        onClose={closeAdding}
      />

      {question && shell.answerQuit && (
        <QuitDialog
          key={question.ticket}
          question={question}
          answer={shell.answerQuit}
          dismiss={() =>
            setQuestion((current) => (current?.ticket === question.ticket ? null : current))
          }
        />
      )}
      <SettingsDialog
        shown={settingsPage}
        settings={settings}
        error={settingsError}
        engine={engine}
        interfaceVersion={interfaceVersion}
        onChange={(patch) => {
          void store.getState().updateSettings(patch);
        }}
        change={(patch) => store.getState().changeSettings(patch)}
        pickFolder={context.pickFolder}
        onReload={() => shell.reload()}
        connection={connection}
        records={downloads}
        visibility={downloads.visibility}
        onClose={() => {
          setSettingsPage(null);
        }}
      />
    </div>
  );
}
