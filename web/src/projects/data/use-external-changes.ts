import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { applyChange, type Review, type Scan, scanDirectory } from "./external-api";
import type { Project } from "./library-api";
import { refreshProjectFiles } from "./use-library";
import { scanKey } from "./working-directory";

// Give recent writes one chance to settle. Don't poll busy or oversized files.
function usePendingCheck(pending: boolean, refetch: () => void) {
  const checked = useRef(false);
  useEffect(() => {
    if (!pending || checked.current) return;
    const timer = setTimeout(() => {
      checked.current = true;
      refetch();
    }, 3000);
    return () => clearTimeout(timer);
  }, [pending, refetch]);
  return () => {
    checked.current = false;
  };
}

function useDirectoryScan(project: Project, rejected: boolean) {
  return useQuery({
    queryKey: [...scanKey(project.id), project.location_id, project.location_revision],
    queryFn: () => scanDirectory(project),
    networkMode: "always",
    // Cache a 404 as unsupported. A rejected write requires an explicit rescan.
    enabled: ({ state }) => state.data !== null && !rejected,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
}

function needsCheck(scan: ReturnType<typeof useDirectoryScan>, idle: boolean) {
  if (!idle || !scan.isSuccess || scan.isFetching) return false;
  return !!scan.data?.changes.some(({ kind }) => kind === "pending");
}

export function useExternalChanges(project: Project) {
  const client = useQueryClient();
  const writing = useRef(false);
  const apply = useMutation({
    mutationFn: ({ scan, review }: { scan: Scan; review: Review }) => applyChange(project.id, scan, review),
    networkMode: "always",
    gcTime: 0,
    onSuccess: () => refreshProjectFiles(client, project.id),
    onSettled: () => {
      writing.current = false;
    },
  });
  const scan = useDirectoryScan(project, apply.isError);
  const resetPendingCheck = usePendingCheck(needsCheck(scan, apply.isIdle), scan.refetch);

  function save(review: Review) {
    if (!scan.data || scan.isFetching || writing.current) return;
    writing.current = true;
    apply.mutate({ scan: scan.data, review });
  }

  function rescan() {
    resetPendingCheck();
    apply.reset();
    void scan.refetch();
  }

  return { scan, apply, save, rescan };
}
