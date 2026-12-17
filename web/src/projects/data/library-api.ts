const libraryApi = "/api/projects/library";

export type Project = {
  id: string;
  title: string;
  source_url: string;
  creator: string | null;
  license: string | null;
  file_name: string;
  revision_id: string;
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
};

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

function projectApi(id: string) {
  return `${libraryApi}/${encodeURIComponent(id)}`;
}

async function read<T>(path: string, signal: AbortSignal): Promise<T> {
  const response = await fetch(path, { signal });
  if (!response.ok) throw new LibraryReadError(response.status);
  return response.json();
}

const saveFallback = "Could not save the project. Try again.";

export async function saveProject(project: ProjectImport): Promise<Project> {
  const response = await fetch(libraryApi, {
    method: "POST",
    headers: { "X-Prism3D-Upload": "1" },
    body: importForm(project),
  }).catch(() => {
    throw new Error(saveFallback);
  });
  return readSaveReply(response);
}

function importForm({ creator, license, ...required }: ProjectImport) {
  const body = new FormData();
  for (const [name, value] of Object.entries(required)) body.set(name, value);
  if (creator) body.set("creator", creator);
  if (license) body.set("license", license);
  return body;
}

async function readSaveReply(response: Response): Promise<Project> {
  const reply: (Partial<Project> & { error?: unknown }) | null = await response.json().catch(() => null);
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
