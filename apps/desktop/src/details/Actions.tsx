import {
  LIMITS,
  type AnswerKind,
  type DownloadDetail,
  type UpdateParams,
  type UpdateClear,
} from "@dlm/protocol";
import { useState } from "react";
import type { Change } from "../state/detailStore";
import { GROUP_STATES } from "../state/groups";
import { strings } from "../strings";
import type { PickFolder } from "./DetailPanel";

const words = strings.detail;
const labels = strings.options;
export const button =
  "rounded border border-line bg-surface px-3 py-1 hover:bg-surface-muted disabled:opacity-50";
const field = "block w-full rounded border border-line bg-surface px-2 py-1";
interface Props {
  detail: DownloadDetail;
  busy: boolean;
  submit(change: Change): void;
}

function Replacement({ submit }: Pick<Props, "submit">) {
  const [value, setValue] = useState("");
  return (
    <div className="space-y-2">
      <label className="block">
        {words.replacement}
        <input
          className={field}
          autoComplete="off"
          spellCheck={false}
          value={value}
          onChange={(event) => setValue(event.target.value)}
        />
      </label>
      <p className="text-xs text-content-muted">{words.retained}</p>
      <button
        className={button}
        disabled={!value.trim()}
        onClick={() => {
          submit({ url: value.trim() });
          setValue("");
        }}
      >
        {words.replace}
      </button>
    </div>
  );
}

/** The form is not submitted to a browser. Discard both fields on every attempt. */
function SignIn({ submit }: Pick<Props, "submit">) {
  const [user, setUser] = useState("");
  const [password, setPassword] = useState("");
  return (
    <div className="space-y-2">
      <label className="block">
        {labels.user}
        <input
          className={field}
          autoComplete="off"
          spellCheck={false}
          value={user}
          onChange={(event) => setUser(event.target.value)}
        />
      </label>
      <label className="block">
        {labels.password}
        <input
          type="password"
          className={field}
          autoComplete="new-password"
          value={password}
          onChange={(event) => setPassword(event.target.value)}
        />
      </label>
      <button
        className={button}
        onClick={() => {
          submit({ answer: { kind: "credentials", user, password } });
          setPassword("");
          setUser("");
        }}
      >
        {words.answers.credentials}
      </button>
    </div>
  );
}

function Recheck({ submit }: Pick<Props, "submit">) {
  const [digest, setDigest] = useState("");
  return (
    <div className="space-y-2">
      <label className="block">
        {words.newDigest}
        <input
          className={field}
          autoComplete="off"
          spellCheck={false}
          value={digest}
          onChange={(event) => setDigest(event.target.value)}
        />
      </label>
      <p className="text-xs text-content-muted">{labels.digestNote}</p>
      <button
        className={button}
        disabled={!digest.trim()}
        onClick={() => submit({ update: { digest: digest.trim() } })}
      >
        {words.check}
      </button>
    </div>
  );
}

export function Actions({ detail, busy, submit }: Props) {
  const { download: row } = detail;
  const wait = row.state === "needs_attention" ? row.attention : undefined;
  const proxy = row.error === "proxy_auth_required";
  const [confirm, setConfirm] = useState<AnswerKind | null>(null);
  const answer = (kind: Exclude<AnswerKind, "credentials">, danger = false) => {
    const label =
      kind === "start_over" && wait === "digest_mismatch" ? words.again : words.answers[kind];
    return (
      <button
        className={button}
        onClick={() => {
          if (danger && confirm !== kind) {
            setConfirm(kind);
            return;
          }
          setConfirm(null);
          submit({ answer: { kind } });
        }}
      >
        {confirm === kind ? words.confirm(label) : label}
      </button>
    );
  };
  if (!wait && !row.error && !detail.error_detail && row.state !== "failed") return null;
  return (
    <fieldset disabled={busy} className="space-y-2 rounded border border-line bg-surface-muted p-3">
      {row.error && <p className="font-semibold text-danger">{words.errors[row.error]}</p>}
      {row.state === "failed" && <p>{words.failed}</p>}
      {wait && <p>{proxy ? words.proxyLogin : words.waits[wait]}</p>}
      {detail.error_detail && <p className="text-xs text-content-muted">{detail.error_detail}</p>}
      {wait === "credentials" && !proxy && (
        <>
          <bdi>{row.url}</bdi>
          <SignIn submit={submit} />
        </>
      )}
      {wait === "url_expired" && <Replacement submit={submit} />}
      {wait === "digest_mismatch" && <Recheck submit={submit} />}
      {wait && (
        <div className="flex flex-wrap gap-2">
          {wait === "file_exists" && (
            <>
              {answer("rename")}
              {answer("overwrite", true)}
              {answer("skip")}
            </>
          )}
          {(wait === "disk_full" || wait === "proxy_setting" || wait === "url_expired") &&
            answer("try_again")}
          {(wait === "cannot_continue" ||
            wait === "source_changed" ||
            wait === "digest_mismatch") &&
            answer("start_over", true)}
          {wait === "private_target" && answer("allow_private", true)}
          {wait === "digest_mismatch" && answer("keep_anyway", true)}
          {confirm && (
            <button className={button} onClick={() => setConfirm(null)}>
              {strings.ask.cancel}
            </button>
          )}
        </div>
      )}
    </fieldset>
  );
}

interface EditProps extends Props {
  pickFolder: PickFolder | undefined;
}
export function Edit(props: EditProps) {
  const { detail } = props;
  const row = detail.download;
  const editable = row.state !== "completed" && !GROUP_STATES.at_work?.includes(row.state);
  const movable = editable && row.downloaded_size === 0;
  // A checkpoint alone never discards an edit in progress. Changes to editable fields do.
  const key = JSON.stringify([
    row.id,
    row.priority,
    detail.max_connections,
    editable,
    movable,
    row.file_name,
    row.folder,
    detail.reference_digest,
    detail.conflict_policy,
    row.url,
  ]);
  return (
    <details className="rounded border border-line p-3">
      <summary className="cursor-pointer font-semibold text-accent">{words.edit}</summary>
      <Fields key={key} {...props} editable={editable} movable={movable} />
    </details>
  );
}

function Fields({
  detail,
  busy,
  submit,
  pickFolder,
  editable,
  movable,
}: EditProps & { editable: boolean; movable: boolean }) {
  const row = detail.download;
  const [priority, setPriority] = useState(row.priority);
  const [policy, setPolicy] = useState(detail.conflict_policy);
  const [limit, setLimit] = useState(detail.max_connections?.toString() ?? "");
  const [folder, setFolder] = useState(row.folder);
  const [name, setName] = useState(row.file_name ?? "");
  const [digest, setDigest] = useState("");
  const [clearDigest, setClearDigest] = useState(false);
  const [choosing, setChoosing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const max = LIMITS.connectionsPerDownload;
  const wrong = limit !== "" && (!/^\d+$/.test(limit) || Number(limit) < 1 || Number(limit) > max);
  const update: Omit<UpdateParams, "id"> = {};
  const clear: UpdateClear[] = [];
  if (priority !== row.priority) update.priority = priority;
  if (policy !== detail.conflict_policy) update.conflict_policy = policy;
  if (limit !== (detail.max_connections?.toString() ?? "")) {
    if (limit === "") clear.push("max_connections");
    else update.max_connections = Number(limit);
  }
  if (movable && folder !== row.folder) update.folder = folder.trim();
  if (movable && name !== (row.file_name ?? "")) {
    if (!name.trim()) clear.push("file_name");
    else update.file_name = name.trim();
  }
  if (clearDigest) clear.push("digest");
  else if (digest.trim()) update.digest = digest.trim();
  if (clear.length) update.clear = clear;
  const choose = async (pick: PickFolder) => {
    setChoosing(true);
    setError(null);
    try {
      const path = await pick(strings.folder.chooseTitle, folder);
      if (path !== null) setFolder(path);
    } catch (reason) {
      setError(strings.folder.notChosen(String(reason)));
    } finally {
      setChoosing(false);
    }
  };
  return (
    <fieldset disabled={busy || choosing} className="mt-3 space-y-3">
      <label className="block">
        {labels.priority}
        <select
          className={field}
          value={priority}
          onChange={(event) => setPriority(event.target.value as typeof priority)}
        >
          {Object.entries(labels.priorityOptions).map(([key, label]) => (
            <option key={key} value={key}>
              {label}
            </option>
          ))}
        </select>
      </label>
      <label className="block">
        {labels.connections}
        <input
          className={field}
          inputMode="numeric"
          value={limit}
          aria-invalid={wrong}
          onChange={(event) => setLimit(event.target.value)}
        />
      </label>
      <p className={wrong ? "text-danger" : "text-xs text-content-muted"}>
        {wrong ? labels.connectionsWrong(String(max)) : labels.connectionsNote(String(max))}
      </p>
      {movable && (
        <>
          <label className="block">
            {labels.name}
            <input
              className={field}
              autoComplete="off"
              spellCheck={false}
              value={name}
              onChange={(event) => setName(event.target.value)}
            />
          </label>
          <p className="text-xs text-content-muted">{labels.nameNote}</p>
          <label className="block">
            {strings.folder.label}
            <input
              className={field}
              autoComplete="off"
              spellCheck={false}
              value={folder}
              onChange={(event) => setFolder(event.target.value)}
            />
          </label>
          {pickFolder && (
            <button className={button} onClick={() => void choose(pickFolder)}>
              {strings.folder.choose}
            </button>
          )}
          {error && <p role="alert">{error}</p>}
        </>
      )}
      {editable && (
        <>
          <label className="block">
            {labels.conflict}
            <select
              className={field}
              value={policy}
              onChange={(event) => setPolicy(event.target.value as typeof policy)}
            >
              {Object.entries(labels.conflictOptions).map(([key, label]) => (
                <option key={key} value={key}>
                  {label}
                </option>
              ))}
            </select>
          </label>
          {row.attention !== "digest_mismatch" && (
            <>
              <label className="block">
                {words.newDigest}
                <input
                  className={field}
                  disabled={clearDigest}
                  value={digest}
                  autoComplete="off"
                  spellCheck={false}
                  onChange={(event) => setDigest(event.target.value)}
                />
              </label>
              <p className="text-xs text-content-muted">{labels.digestNote}</p>
            </>
          )}
          {detail.reference_digest && (
            <label className="block">
              <input
                type="checkbox"
                checked={clearDigest}
                onChange={(event) => setClearDigest(event.target.checked)}
              />{" "}
              {words.clearDigest}
            </label>
          )}
        </>
      )}
      <button
        className={button}
        disabled={wrong || !folder.trim() || Object.keys(update).length === 0}
        onClick={() => submit({ update })}
      >
        {words.save}
      </button>
      {editable && row.attention !== "url_expired" && <Replacement submit={submit} />}
    </fieldset>
  );
}
