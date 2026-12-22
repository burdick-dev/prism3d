import { useMutation, useQuery } from "@tanstack/react-query";
import type { Printer } from "./printers";
import { workshopClient } from "./query";
import {
  isPrintError,
  isRecoveryAction,
  type RecoveryAction,
  type RecoveryAttempt,
  type RecoveryOffer,
  type RecoveryView,
  readRecovery,
  sendRecovery,
  unavailable,
} from "./recovery";

type Snapshot = { view: RecoveryView; checking?: boolean; unread?: boolean };
type RecoveryKey = readonly ["recovery", string, number | string | null];
type Operation = { type: "send"; attempt: RecoveryAttempt } | { type: "check"; code?: string | undefined };

/** A tab remembers the submission even if an uncertain POST is interrupted by a reload. */
function rememberedAttempt(id: string, offer: string, attempt?: RecoveryAttempt): RecoveryAttempt | undefined {
  try {
    const key = `prism3d:recovery:${id}`;
    if (attempt) sessionStorage.setItem(key, JSON.stringify(attempt));
    const saved = sessionStorage.getItem(key);
    if (!saved) return;
    const value = JSON.parse(saved) as Partial<RecoveryAttempt> | null;
    if (value?.offer === offer && isPrintError(value.code) && isRecoveryAction(value.action)) {
      return { offer, code: value.code, action: value.action };
    }
  } catch {
    // If storage is blocked, the query cache still guards the current visit.
  }
  return undefined;
}

function mergeRead(
  view: RecoveryView,
  read: Awaited<ReturnType<typeof readRecovery>>,
  id: string,
  code?: string,
): RecoveryView {
  if (read.state === "ineligible") return read;
  if (read.state === "offered" && read.code === code) return mergeOffer(view, read, id);
  if ("action" in read && matchesReceipt(view, read, code)) return read;
  if (view.state === "pending") return { ...view, state: "not_confirmed" };
  return "action" in view ? view : unavailable;
}

function mergeOffer(view: RecoveryView, read: RecoveryOffer, id: string): RecoveryView {
  // A cached report can still carry the offer that was just submitted. It is not an invitation.
  if ("action" in view && read.offer === view.offer) return view;
  const remembered = rememberedAttempt(id, read.offer);
  return remembered ? { ...remembered, state: "not_confirmed" } : read;
}

function matchesReceipt(view: RecoveryView, receipt: RecoveryAttempt, code?: string) {
  // Only a receipt for this attempt can update it once the displayed fault has changed.
  if ("action" in view) return receipt.offer === view.offer && receipt.action === view.action;
  return receipt.code === code;
}

function cached(key: RecoveryKey): Snapshot {
  return workshopClient.getQueryData<Snapshot>(key) ?? { view: unavailable };
}

async function readSnapshot(
  key: RecoveryKey,
  code?: string,
  signal?: AbortSignal,
  refresh?: boolean,
): Promise<Snapshot> {
  try {
    const read = await readRecovery(key[1], signal, refresh);
    return { view: mergeRead(cached(key).view, read, key[1], code) };
  } catch (error) {
    if (signal?.aborted) throw error;
    return { view: cached(key).view, unread: true };
  }
}

function duringWrite(snapshot: Snapshot) {
  return snapshot.checking || snapshot.view.state === "sending";
}

/** Poll only a matching paused error or an outstanding request. Active checks are always read-only. */
export function useRecovery(printer: Printer, code?: string) {
  const key: RecoveryKey = ["recovery", printer.id, printer.job_started_at ?? printer.job_name];
  const current = cached(key);
  const query = useQuery(
    {
      queryKey: key,
      queryFn: ({ signal }) => readSnapshot(key, code, signal),
      // Don't immediately replace a just-completed POST or active status read with a cached read.
      staleTime: 2000,
      enabled: !duringWrite(current) && (!!code || current.view.state === "pending"),
      refetchInterval: (query) => {
        const state = query.state.data?.view.state;
        if (state === "ineligible") return false;
        if (state === "pending") return 2000;
        return code ? 5000 : false;
      },
    },
    workshopClient,
  );
  const operation = useMutation(
    {
      networkMode: "always",
      retry: false,
      mutationFn: async (operation: Operation): Promise<Snapshot> =>
        operation.type === "send"
          ? { view: await sendRecovery(printer.id, operation.attempt) }
          : readSnapshot(key, operation.code, undefined, true),
      onSuccess: (snapshot) => workshopClient.setQueryData(key, snapshot),
    },
    workshopClient,
  );

  function begin(next: Operation, snapshot: Snapshot) {
    // Cancel a pre-action cached read before it can overwrite the attempt or a fresh status check.
    void workshopClient.cancelQueries({ queryKey: key, exact: true });
    workshopClient.setQueryData(key, snapshot);
    operation.mutate(next);
  }

  function submit(offer: string, action: RecoveryAction) {
    const snapshot = cached(key);
    const view = snapshot.view;
    if (duringWrite(snapshot) || snapshot.unread || view.state !== "offered") return;
    if (view.code !== code || view.offer !== offer || !view.actions.includes(action)) return;
    const attempt = { offer, code, action };
    rememberedAttempt(printer.id, offer, attempt);
    begin({ type: "send", attempt }, { view: { ...attempt, state: "sending" } });
  }

  function check() {
    const snapshot = cached(key);
    if (duringWrite(snapshot) || !canCheck(snapshot.view)) return;
    begin({ type: "check", code }, { view: snapshot.view, checking: true });
  }

  const snapshot = query.data ?? current;
  return { ...snapshot, submit, check };
}

export function canCheck(view: RecoveryView) {
  return view.state === "pending" || view.state === "not_confirmed" || view.state === "stale";
}
