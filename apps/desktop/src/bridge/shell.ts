import { Channel, invoke } from "@tauri-apps/api/core";

import type { ProbeResult } from "../diagnostics/isolation";

/** The few things the interface asks of the desktop shell itself, as opposed to the engine. */
export interface QuitQuestion {
  ticket: number;
  active: number | null;
  tray: boolean;
}
export type QuitAnswer = "quit" | "tray" | "cancel";
export type OpenItem = (downloadId: number, target: "file" | "folder") => Promise<void>;

export interface ShellBridge {
  openItem: OpenItem;
  subscribeQuit(show: (question: QuitQuestion) => void): Promise<boolean>;
  answerQuit(ticket: number, answer: QuitAnswer): Promise<void>;
  /** Tells the shell that the first real state is on screen. Used for start-up measurements. */
  frontendReady(): Promise<void>;

  /** What the shell was asked to do on its command line for diagnostics, if anything. */
  diagnostics(): Promise<ShellDiagnostics>;

  /** Hands the results of the isolation self-test back to the shell. */
  reportIsolation(results: ProbeResult[]): Promise<void>;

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
    reportIsolation: (results) => invoke("shell_report_isolation", { results }),
    reload: () => invoke("shell_reload"),
    pickFolder: (title, startIn) =>
      invoke<string | null>("shell_pick_folder", { title, startIn: startIn ?? null }),
  };
}
