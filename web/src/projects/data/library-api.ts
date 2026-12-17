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
  if (response.status === 201 || response.status === 200) {
    if (!isProject(reply)) throw new Error(saveFallback);
    return reply;
  }
  const error = typeof reply?.error === "string" ? reply.error.trim() : "";
  throw new Error(error || saveFallback);
}

function isProject(reply: Partial<Project> | null): reply is Project {
  return (
    !!reply &&
    [reply.id, reply.title, reply.file_name, reply.source_url, reply.revision_id].every(
      (value) => typeof value === "string" && value.length > 0,
    ) &&
    (reply.creator === null || typeof reply.creator === "string") &&
    (reply.license === null || typeof reply.license === "string")
  );
}
