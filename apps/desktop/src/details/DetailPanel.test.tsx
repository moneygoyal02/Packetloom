import type { AttentionKind, DownloadDetail, DownloadSummary } from "@dlm/protocol";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it } from "vitest";
import { FakeEngine } from "../test/fakeEngine";
import { startedPageData } from "../test/pageData";
import { DetailPanel } from "./DetailPanel";

async function openPanel(
  attention?: AttentionKind,
  patch: Partial<DownloadSummary> = {},
  fields: Partial<DownloadDetail> = {},
) {
  const engine = new FakeEngine();
  const row = engine.add({
    ...(attention ? { state: "needs_attention", attention } : { state: "paused" }),
    ...patch,
  });
  const get = engine.answers["downloads.get"];
  if (!get) throw Error("Missing detail fixture");
  engine.answers["downloads.get"] = (params) => ({ ...get(params), ...fields });
  engine.answers["downloads.resolve"] = () => row;
  engine.answers["downloads.update"] = () => row;
  engine.answers["downloads.refresh_url"] = () => row;
  engine.answers["downloads.compute_digest"] = () => ({ id: row.id, digest: "sha-256:result" });
  const { downloads } = await startedPageData(engine);
  downloads.detail.open(row.id);
  render(
    <DetailPanel
      store={downloads.detail}
      pickFolder={async () => "/chosen"}
      thumbnails={downloads.thumbnails}
      jobs={downloads.jobs}
    />,
  );
  await screen.findByText("Saved parts");
  return { engine, row, downloads };
}

function click(name: string) {
  fireEvent.click(screen.getByRole("button", { name }));
}
function type(name: string, value: string) {
  fireEvent.change(screen.getByLabelText(name), { target: { value } });
}
async function request(engine: FakeEngine, method: string) {
  await waitFor(() => expect(engine.count(method)).toBe(1));
  return engine.requests.find((item) => item.method === method)?.params;
}

it.each([
  ["file_exists", "Rename", "rename", false],
  ["file_exists", "Overwrite", "overwrite", true],
  ["file_exists", "Skip", "skip", false],
  ["source_changed", "Start over", "start_over", true],
  ["cannot_continue", "Start over", "start_over", true],
  ["private_target", "Allow for this download", "allow_private", true],
  ["url_expired", "Try again", "try_again", false],
  ["disk_full", "Try again", "try_again", false],
  ["proxy_setting", "Try again", "try_again", false],
  ["digest_mismatch", "Keep anyway", "keep_anyway", true],
  ["digest_mismatch", "Download again", "start_over", true],
] as const)("answers %s with %s", async (wait, label, kind, confirm) => {
  const { engine, row } = await openPanel(wait);
  click(label);
  if (confirm) {
    expect(engine.count("downloads.resolve")).toBe(0);
    click(`Confirm: ${label}`);
  }
  expect(await request(engine, "downloads.resolve")).toEqual({ id: row.id, answer: { kind } });
});

it("clears both server sign-in fields even on refusal", async () => {
  const { engine, row } = await openPanel("credentials");
  engine.failNext("downloads.resolve", "conflict", "Request refused");
  type("User", "example");
  type("Password", "sample");
  click("Sign in");
  expect(await request(engine, "downloads.resolve")).toEqual({
    id: row.id,
    answer: { kind: "credentials", user: "example", password: "sample" },
  });
  expect(await screen.findByRole("alert")).toHaveTextContent("Request refused");
  expect(screen.getByLabelText("Password")).toHaveValue("");
  expect(screen.getByLabelText("User")).toHaveValue("");
});

it("never asks for a proxy password in a source form", async () => {
  await openPanel("credentials", { error: "proxy_auth_required" });
  expect(screen.getByText(/The proxy needs/)).toBeVisible();
  expect(screen.queryByLabelText("Password")).toBeNull();
});

it("replaces an expired address on the same download", async () => {
  const { engine, row } = await openPanel("url_expired", { downloaded_size: 16 });
  type("New address", ` ${row.url}/new `);
  click("Replace address");
  expect(await request(engine, "downloads.refresh_url")).toEqual({
    id: row.id,
    url: `${row.url}/new`,
  });
  expect(engine.count("downloads.add")).toBe(0);
});

it("asks the engine to recheck rather than download again", async () => {
  const { engine, row } = await openPanel("digest_mismatch");
  type("New expected digest", "crc32:01234567");
  click("Check again");
  expect(await request(engine, "downloads.update")).toEqual({
    id: row.id,
    digest: "crc32:01234567",
  });
  expect(engine.count("downloads.resolve")).toBe(0);
});

it("shows saved ranges, history and the reference separately from a new calculation", async () => {
  const { engine, row } = await openPanel(
    undefined,
    {
      state: "completed",
      total_size: 80,
      downloaded_size: 40,
      integrity: "hash_verified",
    },
    {
      parts: [
        { start: 0, length: 20 },
        { start: 60, length: 20 },
      ],
      history: [{ at: 123, kind: "noted", note: "volume_cannot_sync" }],
      reference_digest: { digest: "crc32:01234567", origin: "checksum_text" },
    },
  );
  expect(screen.getByRole("img").lastElementChild).toHaveStyle({ left: "75%", width: "25%" });
  expect(screen.getByText(/From checksum text/)).toBeVisible();
  expect(screen.getByText(/cannot confirm writes/)).toBeVisible();
  click("Calculate SHA-256");
  expect(await request(engine, "downloads.compute_digest")).toEqual({ id: row.id });
  expect(await screen.findByText("Current file: sha-256:result")).toBeVisible();
  expect(screen.getByText("crc32:01234567")).toBeVisible();
});

it("says which browser handed a download over, and whether it goes with the browser's session", async () => {
  // A download the user added says nothing of an origin.
  await openPanel();
  expect(screen.queryByText("Handed over by")).toBeNull();

  // Handed over by a browser (Phase 7); with its session (Phase 8, subphase 8B): the flag and
  // the browser's name, and nothing of the session itself.
  const { downloads } = await openPanel(undefined, {
    origin: { kind: "browser", browser: "edge", session: true },
  });
  expect(screen.getByText("Microsoft Edge, with its session")).toBeVisible();
  downloads.detail.open(null);

  await openPanel(undefined, { origin: { kind: "browser", browser: "firefox" } });
  expect(screen.getByText("Mozilla Firefox")).toBeVisible();
  expect(screen.queryByText(/with its session/)).toBeNull();
});

it("changes just edited fields, including a picked folder and explicit clear", async () => {
  const { engine, row } = await openPanel(undefined, {}, { max_connections: 3 });
  fireEvent.click(screen.getByText("Change download options"));
  type("Connections at most", "");
  type("Priority", "high");
  type("Name of the file", "changed.dat");
  click("Choose");
  await screen.findByDisplayValue("/chosen");
  click("Save changes");
  expect(await request(engine, "downloads.update")).toEqual({
    id: row.id,
    file_name: "changed.dat",
    folder: "/chosen",
    priority: "high",
    clear: ["max_connections"],
  });
});

it("renders a failure as text, and never moves a partial file", async () => {
  const content = "<img src=x>";
  await openPanel(
    undefined,
    { state: "failed", error: "net_timeout", downloaded_size: 8 },
    { error_detail: content },
  );
  expect(screen.getByText("Connection timed out")).toBeVisible();
  expect(screen.getByText(content)).toBeVisible();
  expect(document.querySelector("img")).toBeNull();
  expect(screen.queryByLabelText("Name of the file")).toBeNull();
});

it("does not keep a removed record actionable", async () => {
  const { engine, row } = await openPanel("file_exists");
  act(() => engine.remove(row.id));
  expect(await screen.findByText(/This download was removed/)).toBeVisible();
  expect(screen.queryByText("Overwrite")).toBeNull();
});

it.each(["paused", "completed"] as const)("opens only by number when %s", async (state) => {
  const engine = new FakeEngine();
  const row = engine.add({ state });
  const { downloads } = await startedPageData(engine);
  downloads.detail.open(row.id);
  const calls: unknown[][] = [];
  render(
    <DetailPanel
      store={downloads.detail}
      pickFolder={undefined}
      openItem={async (...args) => {
        calls.push(args);
      }}
    />,
  );
  const file = await screen.findByRole("button", { name: "Open file" });
  if (state === "paused") {
    expect(file).toBeDisabled();
  } else {
    fireEvent.click(file);
    await waitFor(() => expect(file).toBeEnabled());
    expect(calls).toEqual([[row.id, "file"]]);
  }
  click("Open folder");
  await waitFor(() => expect(calls.at(-1)).toEqual([row.id, "folder"]));
});

it("shows what is on record of the media a download is, with its picture asked for once (Phase 8, subphase 8D)", async () => {
  const media = {
    title: "A walk through the old town (4K)",
    creator: "Town Archive",
    kind: "video" as const,
    duration: 754,
    resolution: "640x360",
  };
  const { engine, row, downloads } = await openPanel();
  expect(screen.queryByRole("heading", { name: "Media" })).toBeNull();
  engine.thumbnails.set(row.id, { kind: "jpeg", bytes: "/9j/4AAQ" });
  // The media manager records what the download is (subphase 8E): the row is told again
  // with its media, and the panel shows it.
  act(() => {
    engine.change(row.id, { media });
  });
  await screen.findByRole("heading", { name: "Media" });
  expect(screen.getByText("A walk through the old town (4K)")).toBeVisible();
  expect(screen.getByText("Town Archive")).toBeVisible();
  expect(screen.getByText("12:34")).toBeVisible();
  expect(screen.getByText("640x360")).toBeVisible();
  // Who makes the transfer (subphase 8E): the engine's own connections, or yt-dlp.
  expect(screen.getByText("By the engine's own connections")).toBeVisible();
  act(() => {
    engine.change(row.id, { media: { ...media, delegated: true } });
  });
  await screen.findByText("Handled by yt-dlp");
  const picture = await screen.findByRole("img", { name: "The picture of the item" });
  expect(picture).toHaveAttribute("src", "data:image/jpeg;base64,/9j/4AAQ");
  await waitFor(() => expect(engine.count("media.thumbnail")).toBe(1));
  // Kept by the page: shown again, nothing is asked again.
  expect(downloads.thumbnails.shown(row.id)).toBe("data:image/jpeg;base64,/9j/4AAQ");
  await downloads.thumbnails.ask(row.id);
  expect(engine.count("media.thumbnail")).toBe(1);
});

/** The offer of a remux, which says what a stream copy leaves out (the audit of 9C, M-f). */
const REMUX_TO_MKV =
  "Put into mkv (stream copy of the picture and the sound; subtitles, attachments and data streams are left out)";

/**
 * The conversions of a completed download (Phase 9, subphase 9C): on the click the engine is
 * asked what the file allows, each offer with the name its output would be given, which can
 * be changed; the job is queued and shown on the row's media; a second job while one is at
 * work is refused with the job named, and can be cancelled from here.
 */
it("offers what the file allows, queues the job, shows it, and cancels the one at work", async () => {
  const media = { title: "Film", kind: "video" as const, duration: 600 };
  const { engine, row } = await openPanel(undefined, { state: "completed", media });
  engine.operations.set(row.id, {
    remux: [{ container: "mkv", name: "film.mkv" }],
    extract_audio: { extension: "m4a", name: "film.m4a" },
    audio: [
      { codec: "aac", name: "film.m4a" },
      { codec: "flac", name: "film.flac" },
    ],
    video: { encoder: "libopenh264", name: "film (h264).mp4" },
    split: { chapters: 3, folder: "film" },
  });
  click("Convert…");
  await screen.findByRole("radio", { name: REMUX_TO_MKV });
  expect(
    screen.getByRole("radio", { name: "Take the sound out, into m4a (stream copy)" }),
  ).toBeVisible();
  expect(screen.getByRole("radio", { name: "Convert the sound to flac" })).toBeVisible();
  expect(
    screen.getByRole("radio", { name: "Convert the picture to H.264 (libopenh264)" }),
  ).toBeVisible();
  expect(
    screen.getByRole("radio", { name: "Split by chapter: 3 files into the folder film" }),
  ).toBeVisible();
  // The first offer is chosen, with its name; the sound's conversion takes a bit rate, the
  // picture's a quality, a split the name of a folder.
  expect(screen.getByLabelText("Name of the output")).toHaveValue("film.mkv");
  fireEvent.click(screen.getByRole("radio", { name: "Convert the sound to aac" }));
  expect(screen.getByLabelText("Name of the output")).toHaveValue("film.m4a");
  expect(screen.getByLabelText("Bit rate of the sound (kbit/s, 32 to 512)")).toHaveValue(128);
  fireEvent.click(
    screen.getByRole("radio", { name: "Split by chapter: 3 files into the folder film" }),
  );
  expect(screen.getByLabelText("Name of the folder")).toHaveValue("film");
  fireEvent.click(
    screen.getByRole("radio", { name: "Convert the picture to H.264 (libopenh264)" }),
  );
  type("Quality of the picture (0 to 51, lower is better; 23 is usual)", "29");
  type("Name of the output", "film small.mp4");
  click("Queue the job");
  await screen.findByText("Queued as job 1. The row says how it goes.");
  expect(engine.converted).toEqual([
    {
      download: row.id,
      operation: "convert",
      video_codec: "h264",
      quality: 29,
      output_name: "film small.mp4",
    },
  ]);
  // The row's media says the job as it goes.
  await screen.findByText("Conversion, waiting (job 1)");
  act(() => {
    engine.jobRuns(1, 42);
  });
  await screen.findByText("Conversion, running 42 % (job 1)");
  // A second job while the first is at work: refused with the job named, and cancelled here.
  click("Convert…");
  await screen.findByRole("radio", { name: REMUX_TO_MKV });
  click("Queue the job");
  await screen.findByText(/a job of this download is at work: convert \(job 1\)/u);
  click("Cancel that job");
  await screen.findByText("The job was cancelled.");
  await screen.findByText("Conversion, cancelled (job 1)");
  expect(engine.jobs.get(1)?.state).toBe("cancelled");
});

/**
 * The engine's refusal of a conversion is said as it is (the audit of 9C, N5): what the file
 * does not allow (`operation_unavailable`) and a name the file system would not take
 * (`bad_request`) are shown with the engine's words, and the cancel of a job is offered for
 * `job_active` alone.
 */
it("says the engine's refusal of a conversion as it is, and offers no cancel for it", async () => {
  const media = { title: "Film", kind: "video" as const, duration: 600 };
  const { engine, row } = await openPanel(undefined, { state: "completed", media });
  engine.operations.set(row.id, {
    remux: [{ container: "mkv", name: "film.mkv" }],
    audio: [],
  });
  click("Convert…");
  await screen.findByRole("radio", { name: REMUX_TO_MKV });
  engine.failNext("media.convert", "operation_unavailable", "the file is in mkv already");
  click("Queue the job");
  const refused = await screen.findByRole("alert");
  expect(refused).toHaveTextContent("the file is in mkv already");
  expect(screen.queryByRole("button", { name: "Cancel that job" })).not.toBeInTheDocument();
  // The offers stay, so that the name can be changed and the job asked for again.
  type("Name of the output", "NUL.mkv");
  engine.failNext(
    "media.convert",
    "bad_request",
    'output_name: the file system does not take "NUL.mkv" as it is; "_NUL.mkv" would be taken',
  );
  click("Queue the job");
  await screen.findByText(/"_NUL\.mkv" would be taken/u);
  expect(screen.queryByRole("button", { name: "Cancel that job" })).not.toBeInTheDocument();
  const asked = engine.requests
    .filter((request) => request.method === "media.convert")
    .map((request) => (request.params as { output_name?: string }).output_name);
  expect(asked).toEqual([undefined, "NUL.mkv"]);
  expect(engine.jobs.size).toBe(0);
});
