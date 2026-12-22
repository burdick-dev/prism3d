import { type QueryClient, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useRef } from "react";
import {
  FileRejected,
  type FileRevision,
  type FileSave,
  getProjectFiles,
  type ProjectHistory,
  pinRevision,
  recordInputs,
  saveFile,
} from "./file-api";
import { recoverImport } from "./import-receipt";
import {
  getInbox,
  getLibrary,
  getProject,
  type Library,
  moveProject,
  type Project,
  type ProjectImport,
  saveProject,
} from "./library-api";
import { refreshWorkingDirectory } from "./working-directory";

const libraryKey = ["library"] as const;
const projectKey = (id: string) => ["project", id] as const;
export const filesKey = (id?: string) => (id === undefined ? ["project-files"] : ["project-files", id]);
// Allow up to 22 polls after the initial read to cover the 30-second server job.
// Count failed reads too so repeated errors cannot keep polling alive.
const detailReadLimit = 23;

export function useLibrary({ enabled = true } = {}) {
  return useQuery({
    queryKey: libraryKey,
    queryFn: ({ signal }) => getLibrary(signal),
    enabled,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
}

export function useInbox(name: string) {
  return useQuery({
    queryKey: ["project-inbox", name],
    queryFn: ({ signal }) => getInbox(name, signal),
    networkMode: "always",
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    gcTime: 0,
  });
}

export function useProject(id: string) {
  return useQuery({
    queryKey: projectKey(id),
    queryFn: ({ signal }) => getProject(id, signal),
    staleTime: ({ state }) => (state.data?.details ? 30_000 : 0),
    refetchInterval: ({ state }) => {
      const reads = state.dataUpdateCount + state.errorUpdateCount;
      return state.data?.details_pending === true && reads < detailReadLimit ? 1_500 : false;
    },
  });
}

export function useProjectFiles(project: Project, { refetchOnMount = true } = {}) {
  return useQuery({
    queryKey: filesKey(project.id),
    queryFn: ({ signal }) => getProjectFiles(project.id, signal),
    refetchOnMount,
    // Older Projects services expose only the initial import.
    enabled: project.file_count !== undefined,
  });
}

export async function refreshProjectFiles(client: QueryClient, id: string) {
  // A scan can finish before the first history read. Never reuse a pre-save request.
  const keys = [filesKey(id), projectKey(id), libraryKey];
  await Promise.all(keys.map((queryKey) => client.cancelQueries({ queryKey })));
  for (const queryKey of keys) void client.invalidateQueries({ queryKey });
  return refreshWorkingDirectory(client, id);
}

class SaveUncertain extends Error {}

/** What a failed file save stands for: refused by the service, possibly committed, or not confirmed. */
export function saveFailure(error: Error | null) {
  if (!error) return undefined;
  const code = error instanceof FileRejected ? "rejected" : error instanceof SaveUncertain ? "uncertain" : "failed";
  return { code, message: error.message };
}

export function useSaveFile() {
  const client = useQueryClient();
  const uncertain = useRef<string | null>(null);
  return useMutation({
    mutationFn: async (attempt: FileSave) => {
      try {
        await saveFile(attempt);
      } catch (error) {
        // A rejection on replay cannot rule out a previous commit. An older
        // service, for example, can reject new fields before looking up the ID.
        if (uncertain.current === attempt.save_id) {
          throw new SaveUncertain(
            "The earlier save may have succeeded. Retry this save or check the project before starting over.",
          );
        }
        if (!(error instanceof FileRejected)) uncertain.current = attempt.save_id;
        throw error;
      }
    },
    networkMode: "always",
    gcTime: 0,
    onSuccess: (_, { id }) => {
      void refreshProjectFiles(client, id);
    },
  });
}

// Keep confirmed metadata even if the next history read fails.
async function updateRevision(
  client: QueryClient,
  id: string,
  revisionId: string,
  change: Partial<Pick<FileRevision, "derivation" | "pinned" | "retention">>,
) {
  const queryKey = filesKey(id);
  await client.cancelQueries({ queryKey });
  client.setQueryData<ProjectHistory>(queryKey, (history) => {
    if (!history) return;
    const files = history.files.map((file) => ({
      ...file,
      revisions: file.revisions.map((revision) => {
        if (revision.id === revisionId) return { ...revision, ...change };
        // Confirmed inputs are protected. Drop their old preview until the server recomputes it.
        if (change.derivation?.revision_ids.includes(revision.id)) return { ...revision, retention: undefined };
        return revision;
      }),
    }));
    return { ...history, files };
  });
}

export function usePinRevision(id: string, revisionId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (pinned: boolean) => pinRevision(id, revisionId, pinned),
    networkMode: "always",
    // Only the server knows how a pin affects the retention preview.
    onSuccess: (_, pinned) => updateRevision(client, id, revisionId, { pinned, retention: undefined }),
    onSettled: () => client.invalidateQueries({ queryKey: filesKey(id) }),
  });
}

export function useRecordInputs() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: recordInputs,
    networkMode: "always",
    gcTime: 0,
    onSuccess: async (derivation, { id, revisionId }) => {
      void refreshWorkingDirectory(client, id);
      // A stale history read must not offer the one-time action again.
      await updateRevision(client, id, revisionId, { derivation });
    },
    onSettled: (_, _error, { id }) => {
      // Another writer or a lost reply may have filled in the inputs already.
      void client.invalidateQueries({ queryKey: filesKey(id) });
    },
  });
}

export function useSaveProject() {
  const client = useQueryClient();
  const attempt = useRef<{ id: string; scope?: string | undefined } | null>(null);
  return useMutation({
    mutationFn: (project: ProjectImport) => {
      if (attempt.current?.id === project.import_id) return recoverImport(project, attempt.current.scope);
      const scope = client.getQueryData<Library>(libraryKey)?.importScope;
      attempt.current = { id: project.import_id, scope };
      return saveProject(project, scope);
    },
    // Fail offline uploads promptly instead of leaving a modal waiting for a reconnect.
    networkMode: "always",
    // Don't retain the uploaded File in the mutation cache after leaving the form.
    gcTime: 0,
    onSuccess: (project) => {
      client.setQueryData(projectKey(project.id), project);
      client.setQueryData<Library>(
        libraryKey,
        (library) =>
          library && { ...library, projects: [project, ...library.projects.filter(({ id }) => id !== project.id)] },
      );
      void client.invalidateQueries({ queryKey: libraryKey });
    },
  });
}

export function useMoveProject() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: moveProject,
    networkMode: "always",
    onSuccess: async (project) => {
      // Neither a detail poll nor a history read should restore the source's
      // location or its retention and grouping rules.
      const queryKey = projectKey(project.id);
      const history = filesKey(project.id);
      await Promise.all([client.cancelQueries({ queryKey }), client.cancelQueries({ queryKey: history })]);
      client.setQueryData(queryKey, project);
      client.setQueryData<Library>(
        libraryKey,
        (library) =>
          library && {
            ...library,
            projects: library.projects.map((current) => (current.id === project.id ? project : current)),
          },
      );
      void client.invalidateQueries({ queryKey: history });
      void client.invalidateQueries({ queryKey: libraryKey });
    },
  });
}
