import { focusManager, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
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

// TanStack tracks document visibility for polling. Also distinguish scans
// started before a tab switch, including a first scan still in flight.
function useVisibleSession() {
  const [session, setSession] = useState(() => Symbol());
  useEffect(
    () =>
      focusManager.subscribe((visible) => {
        if (visible) setSession(Symbol());
      }),
    [],
  );
  return session;
}

function useDirectoryScan(project: Project, rejected: boolean, session: symbol) {
  return useQuery({
    queryKey: [...scanKey(project.id), project.location_id, project.location_revision],
    queryFn: async () => {
      const scan = await scanDirectory(project);
      return scan && { ...scan, session };
    },
    networkMode: "always",
    // Cache a 404 as unsupported. A rejected write requires an explicit rescan.
    enabled: ({ state }) => state.data !== null && !rejected,
    refetchInterval: ({ state }) => (state.data?.capture && !state.error ? 60_000 : false),
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
}

// Each save republishes the manifest. Wait for a fresh scan of that generation
// before submitting another edit. A rejected observation stays manual.
function useCapture(
  scan: ReturnType<typeof useDirectoryScan>,
  session: symbol,
  paused: boolean,
  save: (review: Review) => boolean,
) {
  useEffect(() => {
    if (paused || !focusManager.isFocused() || !scan.isSuccess || !scan.isFetchedAfterMount || scan.isFetching) return;
    if (!scan.data?.capture) return;
    if (scan.data.session !== session) {
      void scan.refetch();
      return;
    }
    const { capture, changes } = scan.data;
    const due = new Set(capture.paths);
    for (const change of changes) {
      if (due.has(change.path) && save({ change, automatic: capture.revision })) break;
    }
  }, [scan, session, paused, save]);
}

function needsCheck(scan: ReturnType<typeof useDirectoryScan>, idle: boolean) {
  if (!idle || !scan.isSuccess || scan.isFetching) return false;
  return !!scan.data?.changes.some(({ kind }) => kind === "pending");
}

export function useExternalChanges(project: Project) {
  const client = useQueryClient();
  const writing = useRef(false);
  const attempted = useRef(new Map<string, string>());
  const [recovering, setRecovering] = useState(false);
  const apply = useMutation({
    mutationFn: ({ scan, review }: { scan: Scan; review: Review }) => applyChange(project.id, scan, review),
    networkMode: "always",
    gcTime: 0,
    onSuccess: () => refreshProjectFiles(client, project.id),
    onSettled: () => {
      writing.current = false;
    },
  });
  const session = useVisibleSession();
  const scan = useDirectoryScan(project, apply.isError, session);
  const resetPendingCheck = usePendingCheck(needsCheck(scan, apply.isIdle), scan.refetch);

  function save(review: Review) {
    if (!scan.data || scan.isFetching || writing.current) return false;
    const { change, automatic } = review;
    const { capture } = scan.data;
    if (capture && change.kind === "modified") {
      // A manual attempt can become due while recovering a lost reply.
      const observation = `${capture.revision}:${change.revision_id}:${change.sha256}`;
      if (automatic && attempted.current.get(change.path) === observation) return false;
      attempted.current.set(change.path, observation);
    }
    writing.current = true;
    apply.mutate({ scan: scan.data, review });
    return true;
  }

  useCapture(scan, session, apply.isPending || apply.isError, save);

  async function rescan() {
    resetPendingCheck();
    if (apply.isError) {
      // A missing receipt doesn't rule out a commit. Keep scans disabled
      // until publication is checked; resetting the error re-enables the scan.
      setRecovering(true);
      await refreshProjectFiles(client, project.id);
      setRecovering(false);
      apply.reset();
      return;
    }
    apply.reset();
    void scan.refetch();
  }

  return { scan, apply, save, rescan, recovering };
}
