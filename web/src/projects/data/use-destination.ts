import { useQuery } from "@tanstack/react-query";
import { useId, useRef, useState } from "react";
import { DestinationConflict, getLocations, ImportRejected, type Project, type ProjectImport } from "./library-api";
import type { useSaveProject } from "./use-library";

function useLocationSnapshot(locked: boolean, sourceId?: string) {
  // Each form gets a snapshot. Refocusing after a download must not pick a new default.
  const query = useQuery({
    queryKey: ["project-locations", useId()],
    queryFn: ({ signal }) => getLocations(signal),
    enabled: !locked,
    networkMode: "always",
    staleTime: Infinity,
    gcTime: 0,
  });
  // A failed refresh can leave the previous locations in the query cache.
  const locations = query.isSuccess && !query.isFetching ? query.data.filter(({ id }) => id !== sourceId) : [];
  return { query, locations };
}

export function useDestination({
  sourceId,
  locked = false,
  initialId = sourceId === undefined ? undefined : "",
}: {
  sourceId?: string;
  locked?: boolean;
  initialId?: string;
}) {
  const { query, locations } = useLocationSnapshot(locked, sourceId);
  // Only a fresh import can suggest the default. An empty choice waits for consent.
  const [choice, choose] = useState(initialId);
  const selected = locations.find(({ id, is_default }) => (choice === undefined ? is_default : id === choice));
  const destination = selected?.available ? selected : undefined;

  function refresh() {
    choose("");
    void query.refetch();
  }

  return { query, locations, selected, destination, choose, refresh };
}

/** Use secure randomness for a version 4 UUID even on local installations served over HTTP. */
function newImportId() {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

export function useImportDestination(save: ReturnType<typeof useSaveProject>, onSuccess: (project: Project) => void) {
  const submitting = useRef(false);
  const conflict = save.error instanceof DestinationConflict;
  // Only a definite rejection releases the attempt. An uncertain retry must reuse its ID and file.
  const pinned = save.error instanceof ImportRejected ? undefined : save.variables;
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

  return { ...choice, pinned, destination, submitting, submit };
}
