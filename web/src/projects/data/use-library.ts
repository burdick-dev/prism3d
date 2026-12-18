import { type QueryClient, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { getProjectFiles, type ProjectHistory, recordInputs, saveFile } from "./file-api";
import { getInbox, getLibrary, getProject, type Library, moveProject, type Project, saveProject } from "./library-api";
import { refreshWorkingDirectory } from "./working-directory";

const libraryKey = ["library"] as const;
const projectKey = (id: string) => ["project", id] as const;
export const filesKey = (id: string) => ["project-files", id] as const;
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

export function useSaveFile() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: saveFile,
    networkMode: "always",
    gcTime: 0,
    onSuccess: (_, { id }) => {
      void refreshProjectFiles(client, id);
    },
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
      const queryKey = filesKey(id);
      await client.cancelQueries({ queryKey });
      client.setQueryData<ProjectHistory>(queryKey, (history) => {
        if (!history) return;
        const files = history.files.map((file) => ({
          ...file,
          revisions: file.revisions.map((revision) =>
            revision.id === revisionId ? { ...revision, derivation } : revision,
          ),
        }));
        return { ...history, files };
      });
      // The cancelled read may also have been fetching a newly saved revision.
      void client.invalidateQueries({ queryKey });
    },
    onError: (_, { id }) => {
      // Another writer or a lost reply may have filled in the inputs already.
      void client.invalidateQueries({ queryKey: filesKey(id) });
    },
  });
}

export function useSaveProject() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: saveProject,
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
      // An older detail poll must not put the project back at the source.
      const queryKey = projectKey(project.id);
      await client.cancelQueries({ queryKey });
      client.setQueryData(queryKey, project);
      client.setQueryData<Library>(
        libraryKey,
        (library) =>
          library && {
            ...library,
            projects: library.projects.map((current) => (current.id === project.id ? project : current)),
          },
      );
      void client.invalidateQueries({ queryKey: libraryKey });
    },
  });
}
