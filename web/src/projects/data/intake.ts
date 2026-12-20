import type { ProjectHistory, ProjectModel } from "./file-api";
import { extension, fileProblem } from "./import-file";
import { checkSources } from "./intake-rights";
import type { InboxSource, Project } from "./library-api";

export type IntakeCandidate = { id: string; name: string };
type Selection = IntakeCandidate | { id: string; member: string } | (InboxSource & { id: string });
type Current = Pick<Project, "id" | "location_revision"> & { history: ProjectHistory };
type Destination =
  | { type: "new"; initial_entry_id: string; title?: string }
  | { type: "existing"; project_id: string; generation: number; location_revision: string };
export type IntakeTarget =
  | { type: "initial_model" }
  | { type: "project" }
  | { type: "model"; model_id: string }
  | { type: "revision"; parent_revision_id: string };

function nameOf(entry: Selection) {
  if ("member" in entry) return entry.member;
  return "file" in entry ? entry.file.name : entry.name;
}

function validSelection(selection: readonly Selection[], destination: Destination, current?: Current) {
  const ids = new Set(selection.map((entry) => entry.id));
  if (ids.has("") || ids.size !== selection.length) return false;
  if (destination.type === "new") return ids.has(destination.initial_entry_id);
  return (
    current?.id === destination.project_id &&
    current.location_revision === destination.location_revision &&
    current.history.generation === destination.generation
  );
}

function decision(entry: Selection, target: IntakeTarget) {
  const { id } = entry;
  if ("file" in entry) {
    const { inbox, file } = entry;
    if (!inbox || !file.version) return null;
    if (/[/\\:]/.test(file.name) || fileProblem([file], false)) return null;
    return { id, target, inbox: { name: inbox, file_name: file.name, version: file.version } };
  }
  return "member" in entry ? { id, target, member: entry.member } : { id, target };
}

function acceptUpdate(history: ProjectHistory, updates: Set<string>, parent: string, name: string) {
  const file = history.files.find(({ revisions }) => revisions.some(({ id }) => id === parent));
  const revision = file?.revisions.find(({ id }) => id === parent);
  if (!file || !revision || updates.has(file.id)) return false;
  if (extension(name) !== extension(revision.file_name) || checkSources(history, [parent])) return false;
  updates.add(file.id);
  return true;
}

function allowed(
  entry: Selection,
  target: IntakeTarget,
  destination: Destination,
  updates: Set<string>,
  current?: Current,
) {
  if (destination.type === "new") {
    return target.type === "initial_model" || (target.type === "project" && entry.id !== destination.initial_entry_id);
  }
  if (!current) return false;
  if (target.type === "model") return current.history.models?.some(({ id }) => id === target.model_id);
  if (target.type === "revision")
    return acceptUpdate(current.history, updates, target.parent_revision_id, nameOf(entry));
  return target.type === "project";
}

function decisions(
  selection: readonly Selection[],
  destination: Destination,
  targets: ReadonlyMap<string, IntakeTarget>,
  current?: Current,
) {
  if (!validSelection(selection, destination, current)) return null;
  const updates = new Set<string>();
  const entries = [];
  for (const entry of selection) {
    const target = targets.get(entry.id);
    if (!target || !allowed(entry, target, destination, updates, current)) return null;
    const reviewed = decision(entry, target);
    if (!reviewed) return null;
    entries.push(reviewed);
  }
  return { destination, entries };
}

/** Offline only. This produces grouping decisions, not storage consent or a request. */
export function previewIntake(
  selection: readonly Selection[],
  destination: Destination,
  targets: ReadonlyMap<string, IntakeTarget>,
  current?: Current,
) {
  const names = selection.map((item) => ({ id: item.id, name: nameOf(item) }));
  const inRange = selection.length >= 1 && selection.length <= 32;
  return {
    groups: suggestGroups(names, current?.history.models),
    plan: inRange ? decisions(selection, destination, targets, current) : null,
  };
}

/** Compare only the leaf of a reviewed design path; a match never selects an action. */
export function suggestGroups(candidates: readonly IntakeCandidate[], models: readonly ProjectModel[] = []) {
  const groups = new Map<string, { entryIds: string[]; names: Set<string>; modelIds: string[] }>();
  for (const { id, name } of candidates) {
    const leaf = name.slice(name.lastIndexOf("/") + 1).toLowerCase();
    const dot = leaf.lastIndexOf(".");
    const stem = dot > 0 ? leaf.slice(0, dot) : leaf;
    const group = groups.get(stem) ?? { entryIds: [], names: new Set<string>(), modelIds: [] };
    group.entryIds.push(id);
    group.names.add(leaf);
    groups.set(stem, group);
  }
  for (const { id, name } of models) groups.get(name.toLowerCase())?.modelIds.push(id);
  return Array.from(groups, ([stem, { entryIds, names, modelIds }]) => ({
    stem,
    entryIds,
    modelIds,
    ambiguous: names.size < entryIds.length || modelIds.length > 1,
  }));
}
