import { type QueryClient, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { isNonEmptyString, LibraryReadError, type Project, projectApi } from "./library-api";
import { saveTimeoutMs } from "./upload";

type Directory = {
  directory: string;
  location_id: string;
  ready: boolean;
  published: boolean;
};

const directoryKey = (id: string) => ["working-directory", id];

export async function refreshWorkingDirectory(client: QueryClient, id: string) {
  const queryKey = directoryKey(id);
  // Invalidation alone would let an in-flight first read report the state before the save.
  await client.cancelQueries({ queryKey });
  await client.invalidateQueries({ queryKey });
}

function relativePath(path: string) {
  if (typeof path !== "string" || path.startsWith("~") || /[:\\\p{Cc}\p{Bidi_Control}]/u.test(path)) return false;
  return path.split("/").every((part) => !["", ".", ".."].includes(part));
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
    mutationFn: () =>
      requestDirectory(project, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({}),
        signal: AbortSignal.timeout(saveTimeoutMs),
      }),
    onSuccess: async (reply) => {
      await client.cancelQueries({ queryKey });
      client.setQueryData(queryKey, reply);
    },
  });
  return { status, publish };
}
