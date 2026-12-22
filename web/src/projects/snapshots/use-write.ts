import { type QueryClient, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { newSaveId } from "../data/upload";
import { filesKey } from "../data/use-library";
import {
  type Capture,
  collection,
  create,
  type Detail,
  markRelease,
  Rejection,
  type Restore,
  restore,
  type Summary,
  snapshotPath,
} from "./api";

type Attempt<T> = { body: T & { request_id: string }; error?: Error };

// The form can unmount while a response is in flight (collapse, navigation, or a different selection).
// Keep the request in this app's cache until confirmed or definitively rejected, never on disk.
function useAttempt<T extends object, Result>(
  path: string,
  write: (body: T) => Promise<Result>,
  confirmed: (result: Result, body: T) => void,
  reloadKey: string[],
) {
  const client = useQueryClient();
  const queryKey = ["snapshot-attempt", path];
  const attempt = useQuery<Attempt<T> | null>({ queryKey, enabled: false, queryFn: () => null, gcTime: Infinity });
  const save = useMutation({
    mutationFn: write,
    networkMode: "always",
    gcTime: 0,
    onSuccess: (result, body) => {
      client.setQueryData(queryKey, null);
      confirmed(result, body);
    },
    onError: (error, body) => client.setQueryData(queryKey, { body, error }),
  });
  const error = attempt.data?.error;
  const stale = error instanceof Rejection && error.status === 409;
  const pinned = error instanceof Rejection ? null : attempt.data?.body;
  const pending = !!pinned && !error;
  const reload = useMutation({
    mutationFn: () => client.refetchQueries({ queryKey: reloadKey }, { throwOnError: true }),
    onSuccess: () => client.setQueryData(queryKey, null),
  });

  function submit(draft: T, onSuccess?: (result: Result) => void) {
    const previous = client.getQueryData<Attempt<T>>(queryKey);
    if (previous && !previous.error) return;
    if (stale) return;
    const body = pinned ?? { ...draft, request_id: newSaveId() };
    client.setQueryData(queryKey, { body });
    save.mutate(body, onSuccess ? { onSuccess } : {});
  }

  return { submit, error, pending, pinned, stale, reload, previous: attempt.data?.body };
}

function remember(client: QueryClient, projectId: string, item: Summary) {
  const queryKey = ["snapshots", projectId];
  void client.cancelQueries({ queryKey, exact: true });
  client.setQueryData<{ snapshots: Summary[] }>(queryKey, (list) => {
    const rows = list?.snapshots ?? [];
    const index = rows.findIndex(({ id }) => id === item.id);
    const snapshots = index < 0 ? [item, ...rows] : rows.map((row) => (row.id === item.id ? item : row));
    return { snapshots };
  });
}

export function useCreate(id: string) {
  const client = useQueryClient();
  const path = collection(id);
  return useAttempt(
    path,
    (body: Capture) => create(path, body),
    (summary) => {
      remember(client, id, summary);
      void client.invalidateQueries({ queryKey: filesKey(id) });
    },
    filesKey(id),
  );
}

export function useRestore(snapshot: Detail) {
  const client = useQueryClient();
  const id = snapshot.project_id;
  const path = `${snapshotPath(id, snapshot.id)}/restore`;
  const queryKey = ["restored-project", path];
  const receipt = useQuery<{ id: string; title: string } | null>({ queryKey, enabled: false, queryFn: () => null });
  const attempt = useAttempt(
    path,
    (body: Restore) => restore(path, body, id),
    (projectId, body) => {
      client.setQueryData(queryKey, { id: projectId, title: body.title });
      void client.invalidateQueries({ queryKey: ["library"] });
    },
    ["project", id],
  );
  return { ...attempt, receipt: receipt.data, clear: () => client.setQueryData(queryKey, null) };
}

export function useRelease(snapshot: Detail) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: () => markRelease(snapshot),
    networkMode: "always",
    onSuccess: (summary) => {
      remember(client, snapshot.project_id, summary);
      const queryKey = ["snapshots", snapshot.project_id, snapshot.id];
      void client.cancelQueries({ queryKey });
      client.setQueryData(queryKey, { ...snapshot, release: true });
    },
  });
}
