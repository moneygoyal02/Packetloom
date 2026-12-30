import { Channel, invoke } from "@tauri-apps/api/core";

import type { ProbeResult } from "../diagnostics/isolation";

/** What the shell asks the page before the program quits with downloads at work. */
export interface QuitQuestion {
  /** The number of the question. The answer names it, and each question is answered once. */
  ticket: number;
  /** How many downloads are at work, or `null` where the engine could not say. */
  active: number | null;
  /** Whether there is a tray icon to stay in. */
  tray: boolean;
  /**
   * Whether the engine can be left at work: the setting "keep downloading after the program is
   * quit" is on (Phase 7). The shell refuses the answer `keep` otherwise.
   */
  background: boolean;
}

/**
 * The answers to it: to quit, to close the window and stay in the tray, to go back, or to quit
 * and leave the engine at work.
 */
export type QuitAnswer = "quit" | "tray" | "cancel" | "keep";

/**
 * Has the system open the completed file of a download, or the folder a download is in. The
 * download is named by its number and never by a path: the shell reads its record itself.
 */
export type OpenItem = (downloadId: number, target: "file" | "folder") => Promise<void>;

/** The few things the interface asks of the desktop shell itself, as opposed to the engine. */
export interface ShellBridge {
  /** Rejects with the shell's reason where nothing was opened for want of it. */
  openItem: OpenItem;

  /**
   * Has the shell hand its question before a quit to `show`, one that waits for its answer at
   * once. Resolves with whether the shell opens files and folders on this system.
   */
  subscribeQuit(show: (question: QuitQuestion) => void): Promise<boolean>;

  /** Answers the question with that number. Rejects where it is no longer the one that waits. */
  answerQuit(ticket: number, answer: QuitAnswer): Promise<void>;

  /** Tells the shell that the first real state is on screen. Used for start-up measurements. */
  frontendReady(): Promise<void>;

  /** What the shell was asked to do on its command line for diagnostics, if anything. */
  diagnostics(): Promise<ShellDiagnostics>;

  /**
   * Hands the results of the isolation self-test back to the shell, with whether the page reached
   * the shell over this bridge once more after its attempts, which they must not break.
   */
  reportIsolation(results: ProbeResult[], bridgeReached: boolean): Promise<void>;

  /**
   * Has the shell load this page again. The page that follows starts from nothing: it shakes
   * hands with the engine anew and reads everything again. The engine is not told, and what it
   * is doing goes on.
   */
  reload(): Promise<void>;

  /**
   * Has the user choose a folder in the system's own dialog, which is called `title` and opens
   * in `startIn` where that is a folder that is there. Resolves with the folder the user chose,
   * or with `null` where the dialog was closed without a choice. Nothing is opened, read or
   * written by it: whether a download may go into the folder is the engine's to say.
   */
  pickFolder(title: string, startIn?: string): Promise<string | null>;
}

export interface ShellDiagnostics {
  /** Loopback port of the test harness's listener, when an isolation self-test was requested. */
  isolation_test_port: number | null;
  /**
   * An address of the machine's own beyond the loopback at which the harness listens on the same
   * port, when it named one: two of the attempts are made against it as well, since a WebView's
   * proxy may treat a destination on the loopback and one beyond it differently (D167).
   */
  isolation_test_outward: string | null;
}

export function createTauriShell(): ShellBridge {
  return {
    openItem: (downloadId, target) => invoke("shell_open", { downloadId, target }),
    subscribeQuit: (show) => {
      const channel = new Channel<QuitQuestion>();
      channel.onmessage = show;
      return invoke<boolean>("shell_subscribe", { channel });
    },
    answerQuit: (ticket, answer) => invoke("shell_quit", { ticket, answer }),
    frontendReady: () => invoke("shell_frontend_ready"),
    diagnostics: () => invoke<ShellDiagnostics>("shell_diagnostics"),
    reportIsolation: (results, bridgeReached) =>
      invoke("shell_report_isolation", { results, bridgeReached }),
    reload: () => invoke("shell_reload"),
    pickFolder: (title, startIn) =>
      invoke<string | null>("shell_pick_folder", { title, startIn: startIn ?? null }),
  };
}
