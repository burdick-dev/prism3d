import type { Derivation, ProjectFile, ProjectHistory } from "./file-api";
import type { Detail, Entry } from "./snapshots-api";

type Contents = Pick<Detail, "models" | "files">;

function latest(file: ProjectFile): Entry {
  const revision = file.revisions.at(-1);
  if (!revision) throw new Error(`File ${file.id} has no revision`);
  return {
    ...revision,
    id: file.id,
    model_id: file.model_id,
    kind: file.kind,
    revision_id: revision.id,
    revision_number: file.revisions.length,
  };
}

export function current(history: ProjectHistory): Contents {
  return { models: history.models ?? [], files: history.files.map(latest) };
}

function index({ models, files }: Contents) {
  const names = new Map(models.map(({ id, name }) => [id, name]));
  const entries = files.map((file) => ({ ...file, group: names.get(file.model_id ?? "") ?? "Project files" }));
  return { models: names, files: new Map(entries.map((file) => [file.id, file])) };
}

type File = Entry & { group: string };

function process(input: Derivation | null) {
  return input && JSON.stringify([input.revision_ids, input.tool, input.settings]);
}

function groupChange(before: File, after: File) {
  if (before.model_id !== after.model_id) return "model assignment";
  if (before.group !== after.group) return "model renamed";
  return undefined;
}

function reasons(before: File, after: File) {
  const changes = [];
  if (before.revision_id !== after.revision_id) changes.push("revision");
  const group = groupChange(before, after);
  if (group) changes.push(group);
  if (process(before.derivation) !== process(after.derivation)) changes.push("derivation");
  return changes;
}

function describe(file: File) {
  return `${file.file_name}, revision ${file.revision_number} · ${file.group}`;
}

function changedFile(before: File, after: File) {
  const changes = reasons(before, after);
  if (changes.length) return `Changed: ${describe(before)} → ${describe(after)} (${changes.join(", ")})`;
  return undefined;
}

function fileChange(before?: File, after?: File) {
  if (!after) return before && `Removed: ${describe(before)}`;
  if (!before) return `Added: ${describe(after)}`;
  return changedFile(before, after);
}

function modelChange(before?: string, after?: string) {
  if (!after) return `Removed model: ${before}`;
  if (!before) return `Added model: ${after}`;
  if (before !== after) return `Changed model: ${before} → ${after}`;
  return undefined;
}

function compare<T>(before: Map<string, T>, after: Map<string, T>, change: (a?: T, b?: T) => string | undefined) {
  const ids = new Set([...before.keys(), ...after.keys()]);
  return Array.from(ids).flatMap((id) => {
    const text = change(before.get(id), after.get(id));
    return text ? [{ id, text }] : [];
  });
}

export function changes(from: Contents, to: Contents) {
  const before = index(from);
  const after = index(to);
  return [...compare(before.models, after.models, modelChange), ...compare(before.files, after.files, fileChange)];
}
