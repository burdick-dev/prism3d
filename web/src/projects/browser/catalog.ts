import type { ProjectFile, ProjectModel } from "../data/file-api";
import type { Project } from "../data/library-api";
import { type Directory, readyForReview, relativePath } from "../data/working-directory";

export type Catalog = {
  project: Project;
  files: ProjectFile[];
  models: ProjectModel[];
  directory: Directory | null;
};

// A revision may have multiple retired copies. Only use paths in the current
// publication, never derive a path from the file's name, model or extension.
export function publishedPaths({ project, directory, files }: Omit<Catalog, "models">) {
  if (directory?.location_revision !== project.location_revision) return;
  if (!readyForReview(directory, project.location_id)) return;
  if (!Array.isArray(directory.files)) return;
  return indexPaths(directory.files, files);
}

type PublishedFile = NonNullable<Directory["files"]>[number];

function indexPaths(published: PublishedFile[], files: ProjectFile[]) {
  if (published.length !== files.length) return;
  const byId = new Map(published.map((entry) => [entry?.id, entry]));
  const paths = new Map<string, string>();
  for (const file of files) {
    const entry = byId.get(file.id);
    if (!currentPath(entry, file)) return;
    paths.set(file.id, entry.path);
  }
  return paths;
}

function currentPath(entry: PublishedFile | undefined, file: ProjectFile): entry is PublishedFile {
  return !!entry?.revision_id && entry.revision_id === file.revisions.at(-1)?.id && relativePath(entry.path);
}

export function tips(file: ProjectFile) {
  const parents = new Set(file.revisions.map((revision) => revision.parent_revision_id));
  return file.revisions.filter((revision) => !parents.has(revision.id));
}

export type Entry = {
  file: ProjectFile;
  name: string;
  model: string;
  path?: string | undefined;
  pinned: boolean;
  branched: boolean;
};

export function catalog({ files, models }: Pick<Catalog, "files" | "models">, paths?: Map<string, string>): Entry[] {
  const names = new Map(models.map((model) => [model.id, model.name]));
  return files.map((file) => ({
    file,
    name: file.revisions.at(-1)?.file_name ?? file.file_name,
    model: names.get(file.model_id ?? "") ?? "Project files",
    path: paths?.get(file.id),
    pinned: file.revisions.some((revision) => revision.pinned),
    branched: tips(file).length > 1,
  }));
}

export type Filters = { query: string; pinned: boolean; branched: boolean; kind: string };
export const emptyFilters: Filters = { query: "", pinned: false, branched: false, kind: "" };

function matches(entry: Entry, query: string) {
  const names = [entry.file.file_name, entry.model, entry.path, entry.file.kind];
  if (names.some((name) => name?.toLowerCase().includes(query))) return true;
  return entry.file.revisions.some(({ file_name }) => file_name.toLowerCase().includes(query));
}

export function filterFiles(entries: Entry[], filters: Filters) {
  const query = filters.query.trim().toLowerCase();
  const flags = (["pinned", "branched"] as const).filter((flag) => filters[flag]);
  return entries.filter(
    (entry) =>
      flags.every((flag) => entry[flag]) &&
      (!filters.kind || entry.file.kind === filters.kind) &&
      matches(entry, query),
  );
}

function groupFor(entry: Entry, folders: boolean) {
  if (!folders || !entry.path) return { key: entry.file.model_id ?? "unassigned", label: entry.model };
  return parentFolder(entry.path);
}

function parentFolder(name: string) {
  const end = name.lastIndexOf("/");
  const path = end < 0 ? "" : name.slice(0, end);
  return { key: `folder:${path}`, label: path || "/" };
}

export function groups(entries: Entry[], folders: boolean) {
  const groups = new Map<string, { label: string; entries: Entry[] }>();
  for (const entry of entries) {
    const { label, key } = groupFor(entry, folders);
    const group = groups.get(key) ?? { label, entries: [] };
    group.entries.push(entry);
    groups.set(key, group);
  }
  return Array.from(groups);
}

export function duplicateNames(names: string[]) {
  const seen = new Set<string>();
  const duplicates = new Set<string>();
  for (const name of names) {
    if (seen.has(name)) duplicates.add(name);
    seen.add(name);
  }
  return duplicates;
}
