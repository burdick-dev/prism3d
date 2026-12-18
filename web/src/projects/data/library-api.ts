import type { SearchResult } from "./api";

const libraryApi = "/api/projects/library";

export type Project = {
  id: string;
  title: string;
  source_url: string;
  creator: string | null;
  license: string | null;
  file_name: string;
  revision_id: string;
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
  thumbnail_url?: string | null;
};

export type Library = {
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
  discovery?: ProjectDiscovery;
};

export function discoveryDetails(result: SearchResult): ProjectDiscovery {
  return { title: result.title, snippet: result.snippet, thumbnail_url: result.thumbnail_url };
}

/** Use secure randomness for a version 4 UUID even on local installations served over HTTP. */
export function newImportId() {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

/** Unlike an interrupted save, a rejected import can be edited before resubmitting. */
export class ImportRejected extends Error {}

export class InvalidFile extends ImportRejected {}

export class DestinationConflict extends ImportRejected {}

export class LibraryReadError extends Error {
  constructor(readonly status: number) {
    super(`Library request failed (${status})`);
  }
}

export function getLibrary(signal: AbortSignal): Promise<Library> {
  return read(libraryApi, signal);
}

export function getInbox(name: string, signal: AbortSignal) {
  return read<{ files: InboxFile[]; truncated: boolean }>(
    `/api/projects/inbox?name=${encodeURIComponent(name)}`,
    signal,
  );
}

export async function getLocations(signal: AbortSignal) {
  const { locations } = await read<{ locations: StorageLocation[] }>("/api/projects/storage/settings", signal);
  return locations.map(({ id, name, kind, is_default, available }) => ({ id, name, kind, is_default, available }));
}

export function getProject(id: string, signal: AbortSignal): Promise<Project> {
  return read(projectApi(id), signal);
}

export function projectDownload({ id, revision_id }: Project) {
  return `${projectApi(id)}/revisions/${encodeURIComponent(revision_id)}/download`;
}

export function projectCover(id: string) {
  return `${projectApi(id)}/cover`;
}

function projectApi(id: string) {
  return `${libraryApi}/${encodeURIComponent(id)}`;
}

async function read<T>(path: string, signal: AbortSignal): Promise<T> {
  const response = await fetch(path, { signal });
  if (!response.ok) throw new LibraryReadError(response.status);
  return response.json();
}

const saveFallback = "Could not save the project. Try again.";
// Allow the service's 120 s upload and 180 s storage limits plus processing time.
const saveTimeoutMs = 330_000;

export async function saveProject(project: ProjectImport): Promise<Project> {
  const response = await fetch(libraryApi, {
    method: "POST",
    headers: { "X-Prism3D-Upload": "1" },
    body: importForm(project),
    signal: AbortSignal.timeout(saveTimeoutMs),
  }).catch(() => {
    throw new Error(saveFallback);
  });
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
    throw new Error(fallback);
  });
  const reply: (Partial<Project> & { error?: unknown }) | null = await response.json().catch(() => null);
  if (response.status !== 200) throw new Error(errorMessage(reply?.error, fallback));
  if (!isProject(reply) || reply.id !== id || reply.location_id !== location_id) throw new Error(fallback);
  return reply;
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

async function readSaveReply(response: Response, source: ImportSource): Promise<Project> {
  const reply: SaveReply | null = await response.json().catch(() => null);
  if (![200, 201].includes(response.status)) throw saveError(response.status, source, reply);
  if (!isProject(reply)) throw new Error(saveFallback);
  return reply;
}

function saveError(status: number, source: ImportSource, reply: SaveReply | null) {
  const error = reply?.error;
  if (status === 409) return new DestinationConflict(errorMessage(error, saveFallback));
  if (status === 413) return new InvalidFile(errorMessage(error, "The 3MF exceeds the size or part limit."));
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

function errorMessage(error: unknown, fallback: string) {
  return (typeof error === "string" ? error.trim() : "") || fallback;
}

function isProject(reply: Partial<Project> | null): reply is Project {
  if (!reply) return false;
  const { id, title, file_name, source_url, revision_id, creator, license } = reply;
  const required = [
    id,
    title,
    file_name,
    source_url,
    revision_id,
    reply.location_id,
    reply.location_revision,
    reply.location_name,
  ];
  const attribution = [creator, license];
  return required.every(isNonEmptyString) && attribution.every(isNullableString) && typeof reply.can_move === "boolean";
}

function isNonEmptyString(value: unknown) {
  return typeof value === "string" && value.length > 0;
}

function isNullableString(value: unknown) {
  return value === null || typeof value === "string";
}
