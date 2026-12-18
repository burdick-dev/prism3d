import { useQuery } from "@tanstack/react-query";
import { useId, useRef, useState } from "react";
import {
  DestinationConflict,
  getLocations,
  InvalidImport,
  newImportId,
  type Project,
  type ProjectImport,
} from "./library-api";
import type { useSaveProject } from "./use-library";

export function useDestination({
  sourceId,
  locked = false,
  requireChoice = false,
}: {
  sourceId?: string;
  locked?: boolean;
  requireChoice?: boolean;
}) {
  // Each form gets a snapshot. Refocusing after a download must not pick a new default.
  const query = useQuery({
    queryKey: ["project-locations", useId()],
    queryFn: ({ signal }) => getLocations(signal),
    enabled: !locked,
    networkMode: "always",
    staleTime: Infinity,
    gcTime: 0,
  });
  const [choice, choose] = useState<string | undefined>(requireChoice ? "" : undefined);
  const locations = query.data?.filter(({ id }) => id !== sourceId) ?? [];
  const suggested = sourceId ? undefined : locations.find(({ is_default }) => is_default);
  const selected = locations.find(({ id }) => id === (choice ?? suggested?.id));
  const destination = selected?.available && !query.isFetching && !query.isError ? selected : undefined;

  function refresh() {
    choose("");
    void query.refetch();
  }

  return { query, locations, selected, destination, choose, refresh };
}

export function useImportDestination(save: ReturnType<typeof useSaveProject>, onSuccess: (project: Project) => void) {
  const submitting = useRef(false);
  const conflict = save.error instanceof DestinationConflict;
  const interrupted = save.isError && !conflict && !(save.error instanceof InvalidImport);
  const pinned = interrupted || save.isPending || save.isSuccess ? save.variables : undefined;
  const choice = useDestination({ locked: !!pinned, requireChoice: conflict });
  const destination = pinned?.destination ?? choice.destination;

  function submit(draft: Omit<ProjectImport, "destination" | "import_id">) {
    if (submitting.current || !destination) return;
    submitting.current = true;
    const attempt = pinned ?? { ...draft, destination, import_id: newImportId() };
    save.mutate(attempt, {
      onSuccess,
      onError: (error) => {
        submitting.current = false;
        if (error instanceof DestinationConflict) choice.refresh();
      },
    });
  }

  return { ...choice, pinned, destination, submitting, submit, interrupted };
}
