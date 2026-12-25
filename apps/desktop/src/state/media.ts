import type {
  Category,
  DownloadSummary,
  MediaEnqueueParams,
  MediaFormat,
  MediaItem,
  MediaKind,
  MediaProbeResult,
  Playlist,
  Thumbnail,
} from "@dlm/protocol";

import { EngineError, type EngineConnection } from "../bridge/engine";
import type { Refused } from "./adding";

// What the Media dialog and the views ask of the media manager, and how they read its answers
// (Phase 8, subphase 8D; docs/phase-8-plan.md, section 4.7). No component is needed for any of it.

function refusedOf(error: unknown): Refused {
  if (error instanceof EngineError) {
    return { code: error.code, message: error.message };
  }
  return { code: "transport", message: error instanceof Error ? error.message : String(error) };
}

/** What became of asking the media manager what an address is. */
export type MediaProbed =
  | { readonly kind: "said"; readonly said: MediaProbeResult }
  | ({ readonly kind: "refused" } & Refused);

/** Asks the media manager what the page at an address is. Nothing is put on record. */
export async function probeMedia(connection: EngineConnection, url: string): Promise<MediaProbed> {
  try {
    return { kind: "said", said: await connection.call("media.probe", { url }) };
  } catch (error) {
    return { kind: "refused", ...refusedOf(error) };
  }
}

/** What became of adding a media item. */
export type MediaAdded =
  | { readonly kind: "added"; readonly row: DownloadSummary }
  | ({ readonly kind: "refused" } & Refused);

/**
 * Adds the item of a probe, in the format chosen: `media.enqueue`, which an engine of this
 * build answers as not served (subphase 8E serves it), and the dialog says so.
 */
export async function enqueueMedia(
  connection: EngineConnection,
  params: MediaEnqueueParams,
): Promise<MediaAdded> {
  try {
    return { kind: "added", row: await connection.call("media.enqueue", params) };
  } catch (error) {
    return { kind: "refused", ...refusedOf(error) };
  }
}

/** What became of importing a playlist (subphase 8F). */
export type PlaylistImported =
  | { readonly kind: "imported"; readonly playlist: Playlist }
  | ({ readonly kind: "refused" } & Refused);

/**
 * Has the engine import the playlist at an address: `media.playlist.import`, which reads every
 * entry of it through yt-dlp and puts the playlist on record, for the Playlists page.
 */
export async function importPlaylist(
  connection: EngineConnection,
  url: string,
): Promise<PlaylistImported> {
  try {
    return { kind: "imported", playlist: await connection.call("media.playlist.import", { url }) };
  } catch (error) {
    return { kind: "refused", ...refusedOf(error) };
  }
}

/**
 * The formats of an item that can be queued: every one, the pair of streams the engine fetches
 * as two transfers and has FFmpeg merge after among them since Phase 9, subphase 9C (in Phase
 * 8 a pair could not be, Decision G); the engine refuses a pair where it finds no FFmpeg
 * (`tool_missing`), and the dialog says so.
 */
export function queueable(formats: readonly MediaFormat[]): MediaFormat[] {
  return [...formats];
}

/**
 * The category the Media dialog proposes for an item, by its kind (docs/phase-8-plan.md,
 * section 4.7): the built-in category Video for a video, Audio for sound alone. `null` where
 * the categories hold neither.
 */
export function categoryFor(kind: MediaKind, categories: readonly Category[]): number | null {
  const name = kind === "video" ? "Video" : "Audio";
  return categories.find((category) => category.is_builtin && category.name === name)?.id ?? null;
}

/**
 * Whether a list of one category is a view of media, whose rows show the columns of the
 * media: the built-in categories Video and Audio, and no other.
 */
export function isMediaView(category: number | null, categories: readonly Category[]): boolean {
  if (category === null) {
    return false;
  }
  const shown = categories.find((one) => one.id === category);
  return (
    shown !== undefined && shown.is_builtin && (shown.name === "Video" || shown.name === "Audio")
  );
}

/** A duration in whole seconds as the columns show it: `h:mm:ss`, or `m:ss` under an hour. */
export function formatSeconds(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(whole / 3600);
  const minutes = Math.floor((whole % 3600) / 60);
  const rest = whole % 60;
  const two = (part: number) => String(part).padStart(2, "0");
  return hours > 0
    ? `${String(hours)}:${two(minutes)}:${two(rest)}`
    : `${String(minutes)}:${two(rest)}`;
}

/** The picture of a thumbnail as an `img` shows it from memory: a data address of its bytes. */
export function dataAddressOf(thumbnail: Thumbnail): string {
  const type = thumbnail.kind === "jpeg" ? "jpeg" : thumbnail.kind === "png" ? "png" : "webp";
  return `data:image/${type};base64,${thumbnail.bytes}`;
}

/** How many thumbnails the page keeps in memory at once (docs/phase-8-plan.md, section 4.7). */
export const THUMBNAILS_KEPT = 50;

/**
 * The thumbnails the page has shown, by the number of their download, the most recent fifty:
 * one is asked of the engine once, when a row that has one is shown, and never for a row that
 * is not shown (docs/architecture.md, section 10.5).
 */
export class Thumbnails {
  private readonly kept = new Map<number, string | null>();
  private readonly asking = new Map<number, Promise<string | null>>();
  /** Who is to be told that a download's picture is to be asked for again. */
  private readonly listeners = new Set<(id: number) => void>();

  constructor(private readonly connection: EngineConnection) {}

  /** The picture of a download's thumbnail, if it was had; `null` where it was asked and refused. */
  shown(id: number): string | null | undefined {
    return this.kept.get(id);
  }

  /** Asks for the thumbnail of a download once, and keeps what came. */
  ask(id: number): Promise<string | null> {
    const kept = this.kept.get(id);
    if (kept !== undefined) {
      return Promise.resolve(kept);
    }
    const asking = this.asking.get(id);
    if (asking !== undefined) {
      return asking;
    }
    const asked = this.connection
      .call("media.thumbnail", { download: id })
      .then(
        (thumbnail) => dataAddressOf(thumbnail),
        () => null,
      )
      .then((picture) => {
        this.asking.delete(id);
        this.keep(id, picture);
        return picture;
      });
    this.asking.set(id, asked);
    return asked;
  }

  private keep(id: number, picture: string | null): void {
    this.kept.delete(id);
    this.kept.set(id, picture);
    while (this.kept.size > THUMBNAILS_KEPT) {
      const oldest = this.kept.keys().next().value;
      if (oldest === undefined) {
        break;
      }
      this.kept.delete(oldest);
    }
  }

  /** The engine took a picture from the file (Phase 9, subphase 9C): what was kept of the
   * refusal goes, and whoever shows the download is told to ask again. */
  again(id: number): void {
    if (this.kept.get(id) === null) {
      this.kept.delete(id);
    }
    for (const listener of this.listeners) {
      listener(id);
    }
  }

  /** Tells `listener` of every download whose picture is to be asked for again; what ends it. */
  onAgain(listener: (id: number) => void): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  /** A download is gone: its picture with it. */
  forget(id: number): void {
    this.kept.delete(id);
  }
}

/** The title of a probed item as the dialog names it, else the address it was probed at. */
export function titleOf(item: MediaItem): string {
  return item.title ?? item.url;
}
