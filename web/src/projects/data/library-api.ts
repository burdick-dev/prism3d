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
};

export type ProjectImport = {
  import_id: string;
  title: string;
  source_url: string;
  creator: string;
  license: string;
  file: File;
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

/** A rejected package needs a different file, not another attempt at the same upload. */
export class InvalidImport extends Error {}

export class LibraryReadError extends Error {
  constructor(readonly status: number) {
    super(`Library request failed (${status})`);
  }
}

export function getLibrary(signal: AbortSignal): Promise<Library> {
  return read(libraryApi, signal);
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
  return readSaveReply(response);
}

function importForm({ import_id, source_url, file, title, creator, license, discovery }: ProjectImport) {
  const body = new FormData();
  body.set("import_id", import_id);
  body.set("source_url", source_url);
  body.set("file", file);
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

async function readSaveReply(response: Response): Promise<Project> {
  const reply: (Partial<Project> & { error?: unknown }) | null = await response.json().catch(() => null);
  if ([413, 422].includes(response.status)) throw new InvalidImport(saveErrorMessage(reply?.error));
  if (![200, 201].includes(response.status)) throw new Error(saveErrorMessage(reply?.error));
  if (!isProject(reply)) throw new Error(saveFallback);
  return reply;
}

function saveErrorMessage(error: unknown) {
  return (typeof error === "string" ? error.trim() : "") || saveFallback;
}

function isProject(reply: Partial<Project> | null): reply is Project {
  if (!reply) return false;
  const { id, title, file_name, source_url, revision_id, creator, license } = reply;
  const required = [id, title, file_name, source_url, revision_id];
  const attribution = [creator, license];
  return required.every(isNonEmptyString) && attribution.every(isNullableString);
}

function isNonEmptyString(value: unknown) {
  return typeof value === "string" && value.length > 0;
}

function isNullableString(value: unknown) {
  return value === null || typeof value === "string";
}
