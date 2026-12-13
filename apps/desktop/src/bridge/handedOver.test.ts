import { describe, expect, it } from "vitest";

import {
  droppedText,
  holdsFiles,
  holdsSomethingToRead,
  MOST_FILE_BYTES,
  MOST_FILES,
  pastedText,
  showAsTaken,
  textOfFiles,
} from "./handedOver";

/** What is dragged, as the document holds it for an event. */
function draggedOf(data: Record<string, string>, files: File[] = []) {
  const types = [...Object.keys(data), ...(files.length > 0 ? ["Files"] : [])];
  return { types, files, dropEffect: "none", getData: (type: string) => data[type] ?? "" };
}

/** An event of a drag that holds this. */
function dragOf(data: Record<string, string>, files: File[] = []): DragEvent {
  return { dataTransfer: draggedOf(data, files) } as unknown as DragEvent;
}

function pasteOf(data: Record<string, string> | null): ClipboardEvent {
  const clipboardData = data === null ? null : { getData: (type: string) => data[type] ?? "" };
  return { clipboardData } as unknown as ClipboardEvent;
}

describe("what the user hands the window", () => {
  it("reads the text of a paste, and nothing of a paste that holds none", () => {
    expect(pastedText(pasteOf({ "text/plain": "one\ntwo", "text/html": "<b>one</b>" }))).toBe(
      "one\ntwo",
    );
    expect(pastedText(pasteOf({ "text/html": "<b>one</b>" }))).toBe("");
    expect(pastedText(pasteOf(null))).toBe("");
  });

  it("knows what it reads of a drag: a text, a link and files, and nothing else", () => {
    expect(holdsSomethingToRead(dragOf({ "text/plain": "x" }))).toBe(true);
    expect(holdsSomethingToRead(dragOf({ "text/uri-list": "x" }))).toBe(true);
    expect(holdsSomethingToRead(dragOf({}, [new File(["x"], "a.txt")]))).toBe(true);
    expect(holdsSomethingToRead(dragOf({ "text/html": "<b>x</b>" }))).toBe(false);
    expect(holdsSomethingToRead({ dataTransfer: null } as unknown as DragEvent)).toBe(false);

    expect(holdsFiles(dragOf({}, [new File(["x"], "a.txt")]))).toBe(true);
    expect(holdsFiles(dragOf({ "text/plain": "x" }))).toBe(false);
  });

  it("shows a drop that is taken as a copy, and one that is not as nothing", () => {
    const dragged = draggedOf({ "text/plain": "x" });
    const drag = { dataTransfer: dragged } as unknown as DragEvent;
    showAsTaken(drag, true);
    expect(dragged.dropEffect).toBe("copy");
    showAsTaken(drag, false);
    expect(dragged.dropEffect).toBe("none");
    // An event that holds nothing is left as it is.
    showAsTaken({ dataTransfer: null } as unknown as DragEvent, true);
  });

  it("reads a dragged link from the list of links, without its remarks, before the text beside it", async () => {
    const drop = dragOf({
      "text/uri-list": "# a remark\r\nfirst-link\r\nsecond-link\r\n",
      "text/plain": "first-link",
    });
    expect(await droppedText(drop)).toEqual({ text: "first-link\nsecond-link", notRead: [] });
  });

  it("reads a dragged text where no list of links comes with it", async () => {
    expect(await droppedText(dragOf({ "text/plain": "some text" }))).toEqual({
      text: "some text",
      notRead: [],
    });
    expect(await droppedText(dragOf({}))).toEqual({ text: "", notRead: [] });
    expect(await droppedText({ dataTransfer: null } as unknown as DragEvent)).toEqual({
      text: "",
      notRead: [],
    });
  });

  it("reads the content of dropped files, one after the other, and is given no path", async () => {
    const drop = dragOf({}, [new File(["first\n"], "one.txt"), new File(["second"], "two.lst")]);
    expect(await droppedText(drop)).toEqual({ text: "first\n\nsecond", notRead: [] });
  });

  it("leaves a file unread that is larger than it reads, and names it", async () => {
    const large = new File([new Uint8Array(MOST_FILE_BYTES + 1)], "large.bin");
    const justFits = new File([new Uint8Array(MOST_FILE_BYTES).fill(97)], "fits.txt");

    const read = await textOfFiles([large, new File(["kept"], "small.txt"), justFits]);

    expect(read.notRead).toEqual(["large.bin"]);
    expect(read.text.startsWith("kept\naaaa")).toBe(true);
    expect(read.text).toHaveLength("kept\n".length + MOST_FILE_BYTES);
  });

  it("reads no more files of one drop than it is held to", async () => {
    const files = Array.from(
      { length: MOST_FILES + 2 },
      (_, index) => new File([String(index)], `${String(index)}.txt`),
    );
    const read = await textOfFiles(files);

    expect(read.text.split("\n")).toHaveLength(MOST_FILES);
    expect(read.notRead).toEqual([`${String(MOST_FILES)}.txt`, `${String(MOST_FILES + 1)}.txt`]);
  });

  it("names a file that could not be read, and reads the others", async () => {
    const broken = new File(["x"], "broken.txt");
    Object.defineProperty(broken, "text", {
      value: () => Promise.reject(new Error("the file is gone")),
    });
    expect(await textOfFiles([broken, new File(["read"], "fine.txt")])).toEqual({
      text: "read",
      notRead: ["broken.txt"],
    });
  });
});
