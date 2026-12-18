import { useQuery } from "@tanstack/react-query";
import { useId, useRef, useState } from "react";
import {
  DestinationConflict,
  getLocations,
  ImportRejected,
  newImportId,
  type Project,
  type ProjectImport,
  type StorageLocation,
} from "./library-api";
import type { useSaveProject } from "./use-library";

export function useDestination({
  sourceId,
  locked = false,
  initialId,
}: {
  sourceId?: string;
  locked?: boolean;
  initialId?: string;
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
  const [choice, choose] = useState(initialId);
  const locations = query.data?.filter(({ id }) => id !== sourceId) ?? [];
  const selected = selectedLocation(locations, choice, sourceId);
  const destination = selected?.available && !query.isFetching && !query.isError ? selected : undefined;

  function refresh() {
    choose("");
    void query.refetch();
  }

  return { query, locations, selected, destination, choose, refresh };
}

function selectedLocation(locations: StorageLocation[], choice?: string, sourceId?: string) {
  if (choice !== undefined) return locations.find(({ id }) => id === choice);
  if (!sourceId) return locations.find(({ is_default }) => is_default);
}

export function useImportDestination(save: ReturnType<typeof useSaveProject>, onSuccess: (project: Project) => void) {
  const submitting = useRef(false);
  const conflict = save.error instanceof DestinationConflict;
  const pinned = save.error instanceof ImportRejected ? undefined : save.variables;
  const interrupted = save.isError && !!pinned;
  const choice = useDestination({ locked: !!pinned, initialId: conflict ? "" : save.variables?.destination.id });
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
