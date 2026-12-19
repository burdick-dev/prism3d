import { focusManager, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { applyChange, type Review, type Scan, scanDirectory } from "./external-api";
import { LibraryReadError, type Project } from "./library-api";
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

type DirectoryScan = ReturnType<typeof useDirectoryScan>;

function currentScan(scan: DirectoryScan) {
  if (!scan.isSuccess || !scan.isFetchedAfterMount || scan.isFetching) return;
  return scan.data;
}

function visibleCapture(scan: DirectoryScan, paused: boolean) {
  if (paused || !focusManager.isFocused()) return;
  const data = currentScan(scan);
  if (data?.capture) return data;
}

// Each save republishes the manifest. Submit at most one edit per scan.
function captureNext({ capture, changes }: Scan, save: (review: Review) => boolean) {
  if (!capture) return;
  const due = new Set(capture.paths);
  changes.some((change) => due.has(change.path) && save({ change, automatic: capture.revision }));
}

function useCapture(scan: DirectoryScan, session: symbol, paused: boolean, save: (review: Review) => boolean) {
  useEffect(() => {
    const data = visibleCapture(scan, paused);
    if (!data) return;
    if (data.session !== session) {
      void scan.refetch();
      return;
    }
    captureNext(data, save);
  }, [scan, session, paused, save]);
}

function needsCheck(scan: DirectoryScan, idle: boolean) {
  return idle && !!currentScan(scan)?.changes.some(({ kind }) => kind === "pending");
}

// A manual attempt can become due while recovering a lost reply. Do not
// automatically retry those bytes, but allow an explicit manual retry.
function useAttempts() {
  const attempted = useRef(new Map<string, string>());
  return ({ capture }: Scan, { change, automatic }: Review) => {
    if (!capture || change.kind !== "modified") return true;
    const observation = `${capture.revision}:${change.revision_id}:${change.sha256}`;
    const previous = attempted.current.get(change.path);
    attempted.current.set(change.path, observation);
    return !automatic || previous !== observation;
  };
}

function isAutomaticRefusal(review: Review, error: unknown) {
  return review.automatic && error instanceof LibraryReadError && error.status === 403;
}

async function applyObservation(id: string, scan: Scan, review: Review) {
  try {
    await applyChange(id, scan, review);
  } catch (error) {
    // The server definitively refused this automatic edit. Refresh the
    // eligible set like a completed attempt, without retrying these bytes.
    if (!isAutomaticRefusal(review, error)) throw error;
  }
}

export function useExternalChanges(project: Project) {
  const client = useQueryClient();
  const writing = useRef(false);
  const beginAttempt = useAttempts();
  const [recovering, setRecovering] = useState(false);
  const apply = useMutation({
    mutationFn: ({ scan, review }: { scan: Scan; review: Review }) => applyObservation(project.id, scan, review),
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
    const data = currentScan(scan);
    if (!data || writing.current || !beginAttempt(data, review)) return false;
    writing.current = true;
    apply.mutate({ scan: data, review });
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
