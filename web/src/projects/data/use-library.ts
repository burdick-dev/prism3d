import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { getLibrary, getProject, type Library, saveProject } from "./library-api";

const libraryKey = ["library"] as const;
const projectKey = (id: string) => ["project", id] as const;

export function useLibrary() {
  return useQuery({
    queryKey: libraryKey,
    queryFn: ({ signal }) => getLibrary(signal),
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
}

export function useProject(id: string) {
  return useQuery({
    queryKey: projectKey(id),
    queryFn: ({ signal }) => getProject(id, signal),
    staleTime: 30_000,
  });
}

export function useSaveProject() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: saveProject,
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
