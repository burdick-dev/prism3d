import type { SearchResult } from "./api";
import type { Claims, ProjectHistory } from "./file-api";
import { newId } from "./id";
import { extension } from "./import-file";
import type { SelectedDesign } from "./import-selection";
import { type IntakeTarget, previewIntake, suggestGroups } from "./intake";
import { creditPlan } from "./intake-credit";
import { discoveryDetails, type InboxSource, type Project } from "./library-api";

export type Credit = Partial<Record<keyof Claims, string>>;
export type Entry = {
  id: string;
  name: string;
  size: number;
  source: SelectedDesign | InboxSource;
  target?: IntakeTarget | undefined;
  credit: Credit;
};

export type Review = {
  entries: Entry[];
  initial: string;
  title: string;
  project?: Project | undefined;
  listing?: SearchResult | undefined;
};

export function entry(source: Entry["source"]): Entry {
  const { name, size } = "kind" in source ? source.file : source;
  return { id: newId(), source, name, size, credit: {} };
}

export function member(item: Entry) {
  return "kind" in item.source ? undefined : item.source.member;
}

export function designation(item: Entry) {
  const ext = extension(item.name);
  if (ext === ".3mf") return "Print profile";
  if ([".stl", ".obj", ".ply"].includes(ext)) return "Mesh";
  if ([".step", ".stp", ".iges", ".igs"].includes(ext)) return "Exchange";
  return "Native CAD";
}

function selection({ id, source, name }: Entry) {
  if ("kind" in source) return { id, ...source };
  return source.member ? { id, member: source.member } : { id, name };
}

function claim({ credit }: Entry) {
  const pairs = Object.entries(credit).map(([key, value]) => [key, value.trim()]);
  const attribution = Object.fromEntries(pairs.filter(([, value]) => value));
  return Object.keys(attribution).length ? { attribution } : {};
}

function destination(review: Review, history?: ProjectHistory) {
  const { project, initial, title } = review;
  if (!project) return { type: "new" as const, initial_entry_id: initial, title: title.trim() || undefined };
  if (history?.generation === undefined) return null;
  return {
    type: "existing" as const,
    project_id: project.id,
    location_revision: project.location_revision,
    generation: history.generation,
  };
}

// Suggestions only place *new* files. A name match can never choose an edit parent.
function placements({ entries, project, initial }: Review) {
  const related = suggestGroups(entries).find((group) => group.entryIds.includes(initial));
  const targets = new Map<string, IntakeTarget>();
  for (const { id, target } of entries) {
    if (!project && id === initial) targets.set(id, { type: "initial_model" });
    else if (target) targets.set(id, target);
    else if (!project && !related?.ambiguous && related?.entryIds.includes(id))
      targets.set(id, { type: "initial_model" });
    else targets.set(id, { type: "project" });
  }
  return targets;
}

function deviceFiles(entries: Entry[]) {
  const files = new Map<string, File>();
  for (const { id, source } of entries) if (!("kind" in source)) files.set(id, source.file);
  return files;
}

function preview(review: Review, targets: Map<string, IntakeTarget>, history?: ProjectHistory) {
  const dest = destination(review, history);
  if (!dest) return null;
  const current = review.project && history ? { ...review.project, history } : undefined;
  return previewIntake(review.entries.map(selection), dest, targets, current);
}

// A listing can supply fallback presentation, never creator or licence claims.
function presentation({ listing, entries, initial, project }: Review) {
  if (!listing || project) return;
  const first = entries.find((item) => item.id === initial);
  if (first?.credit.source_url?.trim() !== listing.url) return;
  return discoveryDetails(listing);
}

export function reviewPlan(review: Review, location: string | undefined, history?: ProjectHistory) {
  const { entries, project } = review;
  const targets = placements(review);
  const result = preview(review, targets, history);
  const location_id = project?.location_id ?? location;
  const group = result?.plan && location_id ? { ...result.plan, location_id } : null;
  const credits = new Map(entries.map((item) => [item.id, claim(item)]));
  const { plan, blocked } = creditPlan(group, credits);
  return {
    plan: plan && { ...plan, discovery: presentation(review) },
    blocked,
    targets,
    files: deviceFiles(entries),
    invalidPlacement: result?.plan === null,
  };
}
