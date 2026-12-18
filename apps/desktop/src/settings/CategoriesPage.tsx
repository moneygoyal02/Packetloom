import type {
  Category,
  CategoryClear,
  ConflictPolicy,
  CreateCategoryParams,
  UpdateCategoryParams,
} from "@dlm/protocol";
import { useId, useState } from "react";

import type { EngineConnection } from "../bridge/engine";
import type { RecordStore } from "../state/recordStore";
import { strings } from "../strings";
import { button, field, Outcome, useSaving } from "./pages";
import { RecordsPage, wordsOf } from "./records";
import type { PickFolder } from "./SettingsDialog";

const words = strings.settings.categories;
const shared = strings.settings.records;
const POLICIES = ["inherit", "ask", "rename", "overwrite", "skip"] as const;

export interface CategoriesPageProps {
  connection: EngineConnection;
  categories: RecordStore<Category>;
  /** Whether the engine lists the capability `categories`. */
  served: boolean;
  pickFolder: PickFolder | undefined;
}

/**
 * The page of the categories (Phase 6, subphase 6F; docs/phase-6-plan.md, sections 4.6 and
 * 4.8): the six that came with the program and the user's own, each as a form with its folder,
 * its endings, the kinds a server may state, its rule for a name and its policy, saved with its
 * button; and the form that adds one. A category that came with the program can be changed and
 * not removed. The page says the one limit of the categories: nothing is moved or renamed after
 * the first byte is on the disk.
 */
export function CategoriesPage({
  connection,
  categories,
  served,
  pickFolder,
}: CategoriesPageProps) {
  return (
    <RecordsPage
      label={strings.settings.pageNames.categories}
      served={served}
      notServed={words.notServed}
      intro={words.intro}
      store={categories}
      none={words.none}
      adding={<CategoryForm category={null} connection={connection} pickFolder={pickFolder} />}
    >
      {(rows) =>
        rows.map((category) => (
          <CategoryForm
            key={category.id}
            category={category}
            connection={connection}
            pickFolder={pickFolder}
          />
        ))
      }
    </RecordsPage>
  );
}

interface Form {
  readonly name: string;
  readonly folder: string;
  readonly extensions: string;
  readonly kinds: string;
  readonly rule: string;
  readonly policy: (typeof POLICIES)[number];
}

function formOf(category: Category | null): Form {
  return {
    name: category?.name ?? "",
    folder: category?.folder ?? "",
    extensions: category?.extensions.join(" ") ?? "",
    kinds: category?.mime_prefixes.join(" ") ?? "",
    rule: category?.name_rule ?? "",
    policy: category?.conflict_policy ?? "inherit",
  };
}

function sameWords(left: readonly string[], right: readonly string[]): boolean {
  return left.length === right.length && left.every((word, index) => word === right[index]);
}

function CategoryForm({
  category,
  connection,
  pickFolder,
}: {
  /** The category the form is for, or `null` for the form that adds one. */
  category: Category | null;
  connection: EngineConnection;
  pickFolder: PickFolder | undefined;
}) {
  const [form, setForm] = useState<Form>(() => formOf(category));
  const [removing, setRemoving] = useState(false);
  const saving = useSaving((params: CreateCategoryParams | UpdateCategoryParams) =>
    "id" in params
      ? connection.call("categories.update", params)
      : connection.call("categories.create", params),
  );
  const deleting = useSaving((id: number) => connection.call("categories.delete", { id }));
  const headingId = useId();
  const ids = useId();
  const of = (name: string) => `${ids}-${name}`;
  const change = (part: Partial<Form>) => {
    setForm((before) => ({ ...before, ...part }));
  };
  const heading = category === null ? words.addHeading : category.name;

  const save = () => {
    const name = form.name.trim();
    if (name === "") {
      saving.refuse(shared.nameMissing);
      return;
    }
    const folder = form.folder.trim();
    const extensions = wordsOf(form.extensions.toLowerCase());
    const kinds = wordsOf(form.kinds.toLowerCase());
    const rule = form.rule.trim();
    const policy: ConflictPolicy | null = form.policy === "inherit" ? null : form.policy;
    if (category === null) {
      saving.save(
        {
          name,
          ...(folder === "" ? {} : { folder }),
          extensions,
          mime_prefixes: kinds,
          ...(rule === "" ? {} : { name_rule: rule }),
          ...(policy === null ? {} : { conflict_policy: policy }),
        },
        () => {
          setForm(formOf(null));
        },
      );
      return;
    }
    const update: UpdateCategoryParams = { id: category.id };
    const clear: CategoryClear[] = [];
    if (name !== category.name) {
      update.name = name;
    }
    if (folder !== (category.folder ?? "")) {
      if (folder === "") {
        clear.push("folder");
      } else {
        update.folder = folder;
      }
    }
    if (!sameWords(extensions, category.extensions)) {
      update.extensions = extensions;
    }
    if (!sameWords(kinds, category.mime_prefixes)) {
      update.mime_prefixes = kinds;
    }
    if (rule !== (category.name_rule ?? "")) {
      if (rule === "") {
        clear.push("name_rule");
      } else {
        update.name_rule = rule;
      }
    }
    if (policy !== (category.conflict_policy ?? null)) {
      if (policy === null) {
        clear.push("conflict_policy");
      } else {
        update.conflict_policy = policy;
      }
    }
    if (clear.length > 0) {
      update.clear = clear;
    }
    saving.save(update);
  };

  return (
    <fieldset
      aria-labelledby={headingId}
      className="flex flex-col gap-3 rounded border border-line p-3"
    >
      <legend id={headingId} className="px-1 font-semibold">
        {heading}
      </legend>
      {category?.is_builtin === true && <p className="text-content-muted">{words.builtIn}</p>}
      <div className="flex flex-col gap-1">
        <label htmlFor={of("name")}>{shared.name}</label>
        <input
          id={of("name")}
          className={field}
          value={form.name}
          maxLength={64}
          spellCheck={false}
          onChange={(event) => {
            change({ name: event.target.value });
          }}
        />
      </div>
      <div className="flex flex-col gap-1">
        <label htmlFor={of("folder")}>{words.folder}</label>
        <div className="flex gap-2">
          <input
            id={of("folder")}
            className={field}
            value={form.folder}
            aria-describedby={of("folder-note")}
            spellCheck={false}
            onChange={(event) => {
              change({ folder: event.target.value });
            }}
          />
          {pickFolder !== undefined && (
            <button
              type="button"
              className={button}
              onClick={() => {
                const startIn = form.folder.trim() === "" ? undefined : form.folder.trim();
                pickFolder(words.chooseTitle(form.name.trim() || heading), startIn).then(
                  (chosen) => {
                    if (chosen !== null) {
                      change({ folder: chosen });
                    }
                  },
                  (error: unknown) => {
                    saving.refuse(error instanceof Error ? error.message : String(error));
                  },
                );
              }}
            >
              {words.choose}
            </button>
          )}
        </div>
        <p id={of("folder-note")} className="text-xs text-content-muted">
          {words.folderNote}
        </p>
      </div>
      <div className="grid grid-cols-2 gap-3">
        <div className="flex flex-col gap-1">
          <label htmlFor={of("extensions")}>{words.extensions}</label>
          <input
            id={of("extensions")}
            className={field}
            value={form.extensions}
            aria-describedby={of("extensions-note")}
            spellCheck={false}
            autoCapitalize="off"
            onChange={(event) => {
              change({ extensions: event.target.value });
            }}
          />
          <p id={of("extensions-note")} className="text-xs text-content-muted">
            {words.extensionsNote}
          </p>
        </div>
        <div className="flex flex-col gap-1">
          <label htmlFor={of("kinds")}>{words.kinds}</label>
          <input
            id={of("kinds")}
            className={field}
            value={form.kinds}
            aria-describedby={of("kinds-note")}
            spellCheck={false}
            autoCapitalize="off"
            onChange={(event) => {
              change({ kinds: event.target.value });
            }}
          />
          <p id={of("kinds-note")} className="text-xs text-content-muted">
            {words.kindsNote}
          </p>
        </div>
        <div className="flex flex-col gap-1">
          <label htmlFor={of("rule")}>{words.rule}</label>
          <input
            id={of("rule")}
            className={field}
            value={form.rule}
            maxLength={255}
            aria-describedby={of("rule-note")}
            spellCheck={false}
            autoCapitalize="off"
            onChange={(event) => {
              change({ rule: event.target.value });
            }}
          />
          <p id={of("rule-note")} className="text-xs text-content-muted">
            {words.ruleNote}
          </p>
        </div>
        <div className="flex flex-col gap-1">
          <label htmlFor={of("policy")}>{words.policy}</label>
          <select
            id={of("policy")}
            className={field}
            value={form.policy}
            onChange={(event) => {
              change({ policy: event.target.value as Form["policy"] });
            }}
          >
            {POLICIES.map((policy) => (
              <option key={policy} value={policy}>
                {words.policyOptions[policy]}
              </option>
            ))}
          </select>
        </div>
      </div>
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          className={button}
          aria-label={
            category === null
              ? `${shared.add}: ${words.addHeading.toLowerCase()}`
              : words.save(category.name)
          }
          disabled={saving.busy}
          onClick={save}
        >
          {category === null ? shared.add : strings.settings.save}
        </button>
        {category !== null && !category.is_builtin && (
          <button
            type="button"
            className={button}
            onClick={() => {
              setRemoving(true);
            }}
          >
            {shared.remove}
          </button>
        )}
      </div>
      <Outcome saving={saving} />
      {removing && category !== null && (
        <div
          role="alertdialog"
          aria-label={words.removeTitle(category.name)}
          className="rounded border border-danger p-3"
        >
          <p className="font-semibold">{words.removeTitle(category.name)}</p>
          <p className="mt-1 text-content-muted">{words.removeBody}</p>
          <div className="mt-3 flex gap-2">
            <button
              type="button"
              className={button}
              onClick={() => {
                setRemoving(false);
              }}
            >
              {shared.cancel}
            </button>
            <button
              type="button"
              className="rounded border border-danger px-3 py-1 text-danger disabled:opacity-50"
              disabled={deleting.busy}
              onClick={() => {
                deleting.save(category.id, () => {
                  setRemoving(false);
                });
              }}
            >
              {deleting.busy ? shared.removing : shared.remove}
            </button>
          </div>
          {deleting.problem !== null && (
            <p role="alert" className="mt-1 text-danger">
              {shared.notRemoved(deleting.problem)}
            </p>
          )}
        </div>
      )}
    </fieldset>
  );
}
