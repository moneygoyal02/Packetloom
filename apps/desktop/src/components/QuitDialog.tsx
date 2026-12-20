import { useLayoutEffect, useRef, useState } from "react";
import type { QuitAnswer, QuitQuestion, ShellBridge } from "../bridge/shell";
import { strings } from "../strings";

interface Props {
  question: QuitQuestion;
  answer: ShellBridge["answerQuit"];
  dismiss(): void;
}

export function QuitDialog({ question, answer, dismiss }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useLayoutEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);
  const choose = (decision: QuitAnswer) => {
    if (busy) return;
    setBusy(true);
    void answer(question.ticket, decision).then(dismiss, (reason: unknown) => {
      setBusy(false);
      setError(String(reason));
    });
  };
  const words = strings.quit;
  return (
    <dialog
      ref={ref}
      aria-labelledby="quit-title"
      aria-describedby="quit-note"
      className="m-auto max-w-[min(30rem,92vw)] rounded-lg bg-surface p-5 text-content shadow-xl"
      onCancel={(event) => {
        event.preventDefault();
        choose("cancel");
      }}
    >
      <h2 className="text-lg font-semibold" id="quit-title">
        {words.title}
      </h2>
      <p className="my-3" id="quit-note">
        {question.active === null ? words.uncertain : words.count(question.active)} {words.note}
      </p>
      {error && (
        <p className="text-danger" role="alert">
          {error}
        </p>
      )}
      <fieldset disabled={busy} className="flex flex-wrap justify-end gap-3">
        <button className="rounded border border-line px-2 py-1" onClick={() => choose("cancel")}>
          {words.cancel}
        </button>
        {question.tray && (
          <button className="rounded border border-line px-2 py-1" onClick={() => choose("tray")}>
            {words.stay}
          </button>
        )}
        {question.background && (
          <button className="rounded border border-line px-2 py-1" onClick={() => choose("keep")}>
            {words.keep}
          </button>
        )}
        <button
          className="rounded border border-danger px-2 py-1 text-danger"
          onClick={() => choose("quit")}
        >
          {words.quit}
        </button>
      </fieldset>
    </dialog>
  );
}
