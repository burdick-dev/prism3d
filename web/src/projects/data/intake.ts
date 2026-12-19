import type { ProjectModel } from "./file-api";

export type IntakeCandidate = { id: string; name: string };
type Selection = IntakeCandidate | { id: string; member: string };
type Destination =
  | { type: "new"; initial_entry_id: string; title?: string }
  | { type: "existing"; project_id: string; generation: number; location_revision: string };
export type IntakeTarget =
  | { type: "initial_model" }
  | { type: "project" }
  | { type: "model"; model_id: string }
  | { type: "revision"; parent_revision_id: string };

function allowed(destination: Destination, id: string, target: IntakeTarget) {
  if (destination.type === "existing") return target.type !== "initial_model";
  if (target.type === "initial_model") return true;
  return target.type === "project" && id !== destination.initial_entry_id;
}

function validSelection(selection: readonly Selection[], destination: Destination) {
  const ids = new Set(selection.map((entry) => entry.id));
  if (ids.size !== selection.length) return false;
  if (destination.type === "existing") return true;
  return ids.has(destination.initial_entry_id);
}

function decision(entry: Selection, destination: Destination, target?: IntakeTarget) {
  if (!target || !allowed(destination, entry.id, target)) return null;
  const member = "member" in entry ? entry.member : undefined;
  return { id: entry.id, member, target };
}

function decisions(
  selection: readonly Selection[],
  destination: Destination,
  targets: ReadonlyMap<string, IntakeTarget>,
) {
  if (!validSelection(selection, destination)) return null;
  const entries: { id: string; member?: string; target: IntakeTarget }[] = [];
  for (const entry of selection) {
    const reviewed = decision(entry, destination, targets.get(entry.id));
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
  models?: readonly ProjectModel[],
) {
  const names = selection.map((item) => ({ id: item.id, name: "member" in item ? item.member : item.name }));
  const inRange = selection.length >= 1 && selection.length <= 32;
  return { groups: suggestGroups(names, models), plan: inRange ? decisions(selection, destination, targets) : null };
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
