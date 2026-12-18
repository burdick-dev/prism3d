import { type QueryClient, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { isNonEmptyString, LibraryReadError, type Project, projectApi } from "./library-api";
import { saveTimeoutMs } from "./upload";

export type Directory = {
  directory: string;
  location_id: string;
  location_revision?: string;
  generation?: number;
  files?: { id: string; revision_id: string; path: string }[];
  ready: boolean;
  published: boolean;
};

const directoryKey = (id: string) => ["working-directory", id];
export const scanKey = (id?: string) => (id === undefined ? ["external-changes"] : ["external-changes", id]);

export function readyForReview(data: Directory | null | undefined, locationId: unknown) {
  if (!data) return false;
  return data.location_id === locationId && data.ready && data.published;
}

export async function refreshWorkingDirectory(client: QueryClient, id: string) {
  const queryKey = directoryKey(id);
  // Invalidation alone would let an in-flight first read report the state before the save.
  await Promise.all([client.cancelQueries({ queryKey }), client.cancelQueries({ queryKey: scanKey(id) })]);
  await client.invalidateQueries({ queryKey });
  // React may not yet have removed the review panel after a failed or pending publish.
  const active = client.getQueriesData<Directory | null>({
    queryKey,
    type: "active",
    predicate: ({ state }) => state.status === "success",
  });
  if (active.some(([[, , locationId], data]) => readyForReview(data, locationId))) {
    await client.invalidateQueries({ queryKey: scanKey(id) });
  }
}

export function relativePath(path: string | null) {
  if (typeof path !== "string" || path.startsWith("~") || /[:\\\p{Cc}\p{Bidi_Control}]/u.test(path)) return false;
  return path.split("/").every((part) => !["", ".", ".."].includes(part));
}

export function directoryPost(body: object): RequestInit {
  return {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(saveTimeoutMs),
  };
}

async function requestDirectory(project: Project, options: RequestInit): Promise<Directory | null> {
  const response = await fetch(`${projectApi(project.id)}/working-directory`, options);
  if (response.status === 404) return null; // Older Projects services have no working directory.
  if (!response.ok) throw new LibraryReadError(response.status);
  const reply: Directory = await response.json();
  if (!validDirectory(reply)) throw new Error("Invalid working directory status.");
  return reply;
}

function validDirectory(reply: Directory) {
  if (!isNonEmptyString(reply?.location_id)) return false;
  const flags = [reply.ready, reply.published];
  return relativePath(reply.directory) && flags.every((flag) => typeof flag === "boolean");
}

export function useWorkingDirectory(project: Project) {
  const client = useQueryClient();
  // Moving, even back to the same location, starts a new read independent of a previous publish.
  const queryKey = [...directoryKey(project.id), project.location_id, project.location_revision];
  const status = useQuery({
    queryKey,
    queryFn: ({ signal }) => requestDirectory(project, { signal }),
  });
  const publish = useMutation({
    networkMode: "always",
    mutationFn: () => requestDirectory(project, directoryPost({})),
    onSuccess: async (reply) => {
      await client.cancelQueries({ queryKey });
      client.setQueryData(queryKey, reply);
    },
  });
  return { status, publish };
}
