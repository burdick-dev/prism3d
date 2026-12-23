import type { SearchResult } from "./api";
import { presentProject } from "./project-presentation";
import { importScopeHeader, saveTimeoutMs, upload } from "./upload";

export const libraryApi = "/api/projects/library";

export type Project = {
  id: string;
  title: string;
  source_url: string | null;
  kind?: "source" | "mesh" | "exchange" | "print" | undefined;
  creator: string | null;
  license: string | null;
  file_name: string;
  file_count?: number;
  revision_id: string;
  original?: { file_name: string; size: number; sha256: string } | undefined;
  location_id: string;
  location_revision: string;
  location_name: string;
  can_move: boolean;
  details?: ProjectDetails | null;
  details_pending?: boolean;
  discovery?: ProjectDiscovery | null;
};

type ProjectDetails = {
  description?: string | null;
  profile_title?: string | null;
  file_size?: number | null;
  plate_count?: number | null;
  has_cover?: boolean | null;
};

type ProjectDiscovery = {
  title?: string | null;
  snippet?: string | null;
  thumbnail_url?: string | null | undefined;
};

export type Library = {
  importScope?: string | undefined;
  storage_configured: boolean;
  projects: Project[];
  inboxes?: string[];
};

export type InboxFile = { name: string; size: number; version: string; modified_at: number };
export type InboxSource = { kind: "inbox"; inbox: string; file: InboxFile };
export type ImportSource = { kind: "local"; file: File } | InboxSource;

export type StorageLocation = {
  id: string;
  name: string;
  kind: "bundled" | "managed" | "external" | "filesystem";
  is_default: boolean;
  available: boolean;
};

export type ProjectImport = {
  import_id: string;
  destination: StorageLocation;
  title: string;
  source_url: string;
  creator: string;
  license: string;
  source: ImportSource;
  discovery?: ProjectDiscovery | undefined;
};

export function discoveryDetails(result: SearchResult): ProjectDiscovery {
  return { title: result.title, snippet: result.snippet, thumbnail_url: result.thumbnail_url };
}

/** Unlike an interrupted save, a rejected import can be edited before resubmitting. */
export class ImportRejected extends Error {}
export class InvalidFile extends ImportRejected {}
export class DestinationConflict extends ImportRejected {}
/** The move may have run, but the client did not receive confirmation. */
export class MoveUnconfirmed extends Error {}

export class LibraryReadError extends Error {
  constructor(readonly status: number) {
    super(`Library request failed (${status})`);
  }
}

export function needsSignIn(error: unknown) {
  return error instanceof LibraryReadError && error.status === 401;
}

export async function getLibrary(signal: AbortSignal): Promise<Library> {
  const response = await fetch(libraryApi, { signal });
  if (!response.ok) throw new LibraryReadError(response.status);
  const library: Library = await response.json();
  const importScope = response.headers.get(importScopeHeader) ?? undefined;
  return { ...library, importScope, projects: library.projects.map(presentProject) };
}

export function getInbox(name: string, signal: AbortSignal) {
  return read<{ files: InboxFile[]; truncated: boolean }>(
    `/api/projects/inbox?name=${encodeURIComponent(name)}`,
    signal,
  );
}

export async function getLocations(signal: AbortSignal) {
  const { locations } = await read<{ locations: StorageLocation[] }>("/api/projects/storage/destinations", signal);
  return locations.map(({ id, name, kind, is_default, available }) => ({ id, name, kind, is_default, available }));
}

export async function getProject(id: string, signal: AbortSignal): Promise<Project> {
  return presentProject(await read<Project>(projectApi(id), signal));
}

export function projectDownload(
  { id, revision_id }: Pick<Project, "id" | "revision_id">,
  kind: "original" | "rebuilt",
) {
  const endpoint = kind === "original" ? "original" : "download";
  return `${projectApi(id)}/revisions/${encodeURIComponent(revision_id)}/${endpoint}`;
}

export function projectCover(id: string) {
  return `${projectApi(id)}/cover`;
}

export function projectApi(id: string) {
  return `${libraryApi}/${encodeURIComponent(id)}`;
}

export async function read<T>(path: string, signal: AbortSignal): Promise<T> {
  const response = await fetch(path, { signal });
  if (!response.ok) throw new LibraryReadError(response.status);
  return response.json();
}

const saveFallback = "Could not save the project. Try again.";

export async function saveProject(project: ProjectImport, scope?: string): Promise<Project> {
  const response = await upload(libraryApi, importForm(project), saveFallback, scope);
  return readSaveReply(response, project.source);
}

type ProjectMove = { id: string; source_id: string; location_id: string; location_revision: string };

export async function moveProject({ id, source_id, location_id, location_revision }: ProjectMove): Promise<Project> {
  const fallback = "Could not move the project. Try again.";
  const response = await fetch(`${projectApi(id)}/move`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ source_id, location_id, location_revision }),
    signal: AbortSignal.timeout(saveTimeoutMs),
  }).catch(() => {
    throw new MoveUnconfirmed(fallback);
  });
  const reply = await projectReply(response);
  if (!response.ok) throw new Error(errorMessage(reply?.error, fallback));
  if (response.status !== 200) throw new MoveUnconfirmed(errorMessage(reply?.error, fallback));
  if (!confirmsMove(reply, id, location_id)) throw new MoveUnconfirmed(fallback);
  return presentProject(reply);
}

function confirmsMove(reply: Partial<Project> | null, id: string, locationId: string): reply is Project {
  return isProject(reply) && reply.id === id && reply.location_id === locationId;
}

function importForm({ import_id, destination, source_url, source, title, creator, license, discovery }: ProjectImport) {
  const body = new FormData();
  body.set("import_id", import_id);
  body.set("location_id", destination.id);
  body.set("source_url", source_url);
  if (source.kind === "local") {
    body.set("file", source.file);
  } else {
    body.set("inbox", source.inbox);
    body.set("inbox_file", source.file.name);
    body.set("inbox_version", source.file.version);
  }
  const optional = {
    title,
    creator,
    license,
    search_title: discovery?.title,
    search_snippet: discovery?.snippet,
    search_thumbnail_url: discovery?.thumbnail_url,
  };
  for (const [name, value] of Object.entries(optional)) {
    if (value) body.set(name, value);
  }
  return body;
}

type SaveReply = Partial<Project> & { error?: unknown; code?: unknown };

function projectReply(response: Response): Promise<SaveReply | null> {
  return response.json().catch(() => null);
}

async function readSaveReply(response: Response, source: ImportSource): Promise<Project> {
  const reply = await projectReply(response);
  if (![200, 201].includes(response.status)) throw saveError(response.status, source, reply);
  if (!isProject(reply)) throw new Error(saveFallback);
  return presentProject(reply);
}

function saveError(status: number, source: ImportSource, reply: SaveReply | null) {
  const error = reply?.error;
  if (status === 409) return new DestinationConflict(errorMessage(error, saveFallback));
  if (status === 413)
    return new InvalidFile(errorMessage(error, "The service reached a processing limit for this 3MF."));
  if (status === 422) return validationError(source, reply);
  return new Error(errorMessage(error, saveFallback));
}

function validationError(source: ImportSource, reply: SaveReply | null) {
  const message = errorMessage(reply?.error, "");
  if (!message) {
    const fallback =
      source.kind === "inbox"
        ? "The Inbox file changed or is invalid. Reopen the Inbox to refresh and select a 3MF again."
        : "Choose a valid 3MF file again.";
    return new InvalidFile(fallback);
  }
  return reply?.code === "invalid_file" ? new InvalidFile(message) : new ImportRejected(message);
}

export function errorMessage(error: unknown, fallback: string) {
  return (typeof error === "string" ? error.trim() : "") || fallback;
}

export function isProject(reply: Partial<Project> | null): reply is Project {
  if (!reply) return false;
  const { id, title, file_name, revision_id } = reply;
  const required = [id, title, file_name, revision_id, reply.location_id, reply.location_revision, reply.location_name];
  return required.every(isNonEmptyString) && validAttribution(reply) && typeof reply.can_move === "boolean";
}

function validAttribution({ source_url, creator, license }: Partial<Project>) {
  if (source_url !== null && !isNonEmptyString(source_url)) return false;
  return [creator, license].every(isNullableString);
}

export function isNonEmptyString(value: unknown) {
  return typeof value === "string" && value.length > 0;
}

function isNullableString(value: unknown) {
  return value === null || typeof value === "string";
}
