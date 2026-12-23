import type { Claims, ProjectHistory } from "../project-files/file-api";
import { newId } from "../screen/id";
import type { Project } from "../screen/library";
import { webUrl } from "../screen/web-url";
import { extension } from "./file-problems";
import type { InboxSource } from "./intake-api";
import { type ListingResult, listingPresentation } from "./listing";
import { type IntakeTarget, previewIntake, suggestGroups } from "./placements";
import type { SelectedDesign } from "./selection";

export type Credit = Partial<Record<keyof Claims, string>>;

export interface Entry {
  readonly id: string;
  readonly name: string;
  readonly size: number;
  readonly source: SelectedDesign | InboxSource;
  readonly target?: IntakeTarget | undefined;
  readonly credit: Credit;
}

export interface Review {
  readonly entries: readonly Entry[];
  readonly initial: string;
  readonly title: string;
  readonly projectId?: string | undefined;
  readonly listing?: ListingResult | undefined;
}

function entry(source: Entry["source"], listing?: ListingResult): Entry {
  const { name, size } = "kind" in source ? source.file : source;
  return { id: newId(), source, name, size, credit: listing ? { source_url: listing.url } : {} };
}

export function startReview(sources: readonly Entry["source"][], listing?: ListingResult): Review {
  const entries = sources.map((source) => entry(source, listing));
  return { entries, initial: entries[0]?.id ?? "", title: "", listing };
}

export function appendReview(review: Review, selected: readonly SelectedDesign[]): Review {
  if (selected.length + review.entries.length > 32) throw new Error("Choose up to 32 files for one project.");
  if (review.entries.some(member) && selected.some((item) => item.member)) {
    throw new Error("Save one ZIP at a time. Remove the first ZIP to replace it.");
  }
  return { ...review, entries: [...review.entries, ...selected.map((source) => entry(source, review.listing))] };
}

export function removeEntry(review: Review, removed: Entry) {
  // ZIP members can only be removed together: the original ZIP travels intact.
  const entries = member(removed)
    ? review.entries.filter((item) => !member(item))
    : review.entries.filter((item) => item.id !== removed.id);
  const [first] = entries;
  if (!first) return undefined;
  return {
    ...review,
    entries,
    initial: entries.some((item) => item.id === review.initial) ? review.initial : first.id,
  };
}

export function member(item: Entry) {
  return "kind" in item.source ? undefined : item.source.member;
}

export function entryLabel(item: Entry, entries: readonly Entry[]) {
  const path = member(item) ?? item.name;
  return entries.filter((other) => (member(other) ?? other.name) === path).length === 1
    ? path
    : `${path} (file ${entries.indexOf(item) + 1})`;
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

function cleanCredit(credit: Credit) {
  const pairs = Object.entries(credit).map(([key, value]) => [key, value.trim()]);
  const attribution: Credit = Object.fromEntries(pairs.filter(([, value]) => value));
  return Object.keys(attribution).length ? attribution : undefined;
}

function validCredit(credit: Credit) {
  const denoted = Object.values(credit).every(
    (value) => !value.includes("\0") && new TextEncoder().encode(value).length <= 4096,
  );
  return (
    denoted && [credit.source_url, credit.license_url].every((value) => value === undefined || webUrl(value) !== null)
  );
}

export interface BoundProject {
  readonly project: Project;
  readonly history: ProjectHistory;
  readonly binding: { project_id: string; generation: number; location_revision: string };
}

function destination(review: Review, current?: BoundProject) {
  if (!review.projectId)
    return { type: "new" as const, initial_entry_id: review.initial, title: review.title.trim() || undefined };
  if (current?.project.id !== review.projectId) return null;
  return { type: "existing" as const, ...current.binding };
}

// Stems can suggest placement in a new project, never an edit parent.
function placements({ entries, projectId, initial }: Review) {
  const related = suggestGroups(entries).find((group) => group.entryIds.includes(initial));
  const targets = new Map<string, IntakeTarget>();
  for (const { id, target } of entries) {
    if (projectId) targets.set(id, target ?? { type: "project" });
    else if (id === initial) targets.set(id, { type: "initial_model" });
    else if (target) targets.set(id, target);
    else targets.set(id, { type: !related?.ambiguous && related?.entryIds.includes(id) ? "initial_model" : "project" });
  }
  return targets;
}

function deviceFiles(entries: readonly Entry[]) {
  const files = new Map<string, File>();
  for (const { id, source } of entries) if (!("kind" in source)) files.set(id, source.file);
  return files;
}

function presentation({ listing, entries, initial, projectId }: Review) {
  if (!listing || projectId) return;
  const first = entries.find((item) => item.id === initial);
  return first?.credit.source_url?.trim() === listing.url ? listingPresentation(listing) : undefined;
}

export function reviewPlan(review: Review, location: string | undefined, current?: BoundProject) {
  const targets = placements(review);
  const dest = destination(review, current);
  const currentHistory = current ? { ...current.project, history: current.history } : undefined;
  const group = dest && previewIntake(review.entries.map(selection), dest, targets, currentHistory);
  const location_id = current?.project.location_id ?? location;
  const { entries, blocked } = attachCredit(review.entries, group);
  const plan =
    group && entries && location_id && !blocked.size
      ? { ...group, entries, location_id, discovery: presentation(review) }
      : null;
  return {
    plan,
    blocked,
    targets,
    files: deviceFiles(review.entries),
    invalidPlacement: dest !== null && group === null,
  };
}

function attachCredit(selected: readonly Entry[], group: ReturnType<typeof previewIntake> | null) {
  const credits = new Map(selected.map(({ id, credit }) => [id, cleanCredit(credit)]));
  const blocked = new Set(
    Array.from(credits)
      .filter(([, credit]) => credit && !validCredit(credit))
      .map(([id]) => id),
  );
  const entries = group?.entries.map((value) => ({ ...value, attribution: credits.get(value.id) }));
  return { entries, blocked };
}
