/**
 * What the user hands the window from outside: a paste, a drop, and a file picked in the
 * WebView's own file chooser (docs/phase-5b-plan.md, section 4.5).
 *
 * This file is the one place where the page reads what a paste or a drop holds, and it reads
 * only that: the text of the one paste the user makes, what was dragged, and the content of the
 * files that were handed over. It watches no clipboard and asks for none; it is given no path
 * of a file, and opens none.
 */

/** The most bytes of one file that are read as text: four mebibytes. */
export const MOST_FILE_BYTES = 4 * 1024 * 1024;

/** The most files of one drop that are read. */
export const MOST_FILES = 16;

/** What was handed over, as text. */
export interface HandedOver {
  /** The text that was pasted or dragged, and the content of the files, one after the other. */
  readonly text: string;
  /** The names of the files that were not read: larger than is read, one too many, or unreadable. */
  readonly notRead: readonly string[];
}

/** The text of a paste the user makes: what the document hands over with the event. */
export function pastedText(event: ClipboardEvent): string {
  return event.clipboardData?.getData("text/plain") ?? "";
}

/** Whether something is dragged that the page reads: a text, a link, or files. */
export function holdsSomethingToRead(event: DragEvent): boolean {
  const types = event.dataTransfer?.types ?? [];
  return types.includes("Files") || types.includes("text/uri-list") || types.includes("text/plain");
}

/** Whether files are dragged. Dropped where nobody takes them, a WebView would go to the first. */
export function holdsFiles(event: DragEvent): boolean {
  return (event.dataTransfer?.types ?? []).includes("Files");
}

/**
 * Says what a drop would be, for the pointer to show: a copy where the page takes it, since
 * nothing is moved from where it came, and nothing at all where the page does not.
 */
export function showAsTaken(event: DragEvent, taken: boolean): void {
  if (event.dataTransfer !== null) {
    event.dataTransfer.dropEffect = taken ? "copy" : "none";
  }
}

/**
 * What a drop holds: the links or the text that were dragged, and the content of dropped files.
 * What the event holds is taken out of it at once, while the event is being handled; the files
 * are read afterwards.
 */
export function droppedText(event: DragEvent): Promise<HandedOver> {
  const transfer = event.dataTransfer;
  if (transfer === null) {
    return Promise.resolve({ text: "", notRead: [] });
  }
  // A list of links is the more exact of the two forms a dragged link comes in. Its lines
  // that begin with a number sign are remarks.
  const links = transfer
    .getData("text/uri-list")
    .split(/\r?\n/)
    .filter((line) => line !== "" && !line.startsWith("#"))
    .join("\n");
  const dragged = links === "" ? transfer.getData("text/plain") : links;
  const files = [...transfer.files];
  return textOfFiles(files).then(({ text, notRead }) => ({
    text: [dragged, text].filter((part) => part !== "").join("\n"),
    notRead,
  }));
}

/**
 * The content of files the user dropped or picked, as text. A file is read whole or not at
 * all: one that is larger than is read, or one too many, is named among those not read.
 */
export async function textOfFiles(files: readonly File[]): Promise<HandedOver> {
  const texts: string[] = [];
  const notRead: string[] = [];
  for (const [index, file] of files.entries()) {
    if (index >= MOST_FILES || file.size > MOST_FILE_BYTES) {
      notRead.push(file.name);
      continue;
    }
    try {
      texts.push(await file.text());
    } catch {
      notRead.push(file.name);
    }
  }
  return { text: texts.join("\n"), notRead };
}
