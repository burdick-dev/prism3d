import { useEffect, useState } from "react";
import {
  type Accounts,
  type Change,
  type Checks,
  type Connection,
  changeAccount,
  connect,
  type Destination,
  type Discovery,
  type Enrollment,
  enroll,
  type Printer,
  PrusaError,
  readAccounts,
  testPrinters,
} from "./api";
import { failure, type Problem, signInReturn, stale } from "./notices";

type Panel = { mode: "manage" | "remove"; account: Connection } | { mode: "connect"; account?: Connection };
type View = {
  accounts?: Accounts | undefined;
  guest?: boolean;
  panel?: Panel | undefined;
  error?: Problem | undefined;
  notice?: string | undefined;
  discovery?: Discovery | undefined;
  retryDiscovery?: boolean;
  reviewing?: boolean;
  checks?: Checks;
  added?: boolean;
};
type PrinterJob =
  | { action: "test-printers"; account: Connection; printers: Printer[] }
  | { action: "enroll"; account: Connection; printers: Enrollment[] };
export type PrusaReturn = ReturnType<typeof signInReturn>;
type Load = { action: "load"; callback?: PrusaReturn };
type Job = Load | { action: "connect"; name: string; account?: Connection | undefined } | PrinterJob | Change;
type State = { view: View; job?: Job | undefined; retry?: Load | undefined };

function loadFailure(error: unknown): View {
  if (error instanceof PrusaError && error.status === 401) return { guest: true };
  return { error: { code: "load_failed", message: "Could not load your Prusa connections. Try again." } };
}

async function load(callback: PrusaReturn | undefined, signal: AbortSignal): Promise<View> {
  const accounts = await readAccounts(signal);
  signal.throwIfAborted();
  if (!accounts.enabled || !callback?.id) return { accounts, error: callback?.error };
  const account = accounts.connections.find(({ id }) => id === callback.id);
  if (account?.status !== "connected") return { accounts, error: stale };
  return { accounts, panel: { mode: "manage", account } };
}

function refreshed(accounts: Accounts, change: Change | PrinterJob, update: View = {}): View {
  const { action, account } = change;
  const latest = accounts.connections.find(({ id }) => id === account.id);
  if (action === "disconnect" && !latest) return { accounts, notice: "Prusa connection removed from your profile." };
  if (
    !accounts.enabled ||
    latest?.revision !== account.revision ||
    latest.status !== "connected" ||
    action === "disconnect"
  ) {
    return { accounts, error: stale };
  }
  const notice = action === "test" ? "Connection test passed." : undefined;
  return { ...update, accounts, panel: { mode: "manage", account: latest }, notice };
}

async function failedChange(error: unknown, job: Job, view: View, signal: AbortSignal): Promise<View> {
  const problem = failure(error);
  if (error instanceof PrusaError) {
    if (error.status === 401) return { guest: true };
    if (job.action === "test-printers" || job.action === "enroll") {
      if (error.status === 409) {
        return refreshed(await readAccounts(signal), job, {
          error: {
            code: "printers_changed",
            message: "Printer access or availability changed. Check for printers again before adding them.",
          },
          retryDiscovery: true,
        });
      }
      if (error.status === 422) {
        return { ...view, error: { code: "selection", message: "Check your printer selection, names and locations." } };
      }
    }
    if (error.status === 409) return { accounts: await readAccounts(signal), error: problem };
  }
  return { ...view, error: problem, retryDiscovery: job.action === "printers" };
}

async function run(job: Job, view: View, destination: Destination, signal: AbortSignal): Promise<View> {
  if (job.action === "load") return load(job.callback, signal);
  let update: View;
  try {
    if (job.action === "connect") {
      const url = await connect(job.name, job.account, destination, signal);
      if (!signal.aborted) window.location.assign(url);
      return { accounts: view.accounts };
    }
    if (job.action === "enroll") {
      await enroll(job.account, job.printers, signal);
      return { ...view, added: true };
    }
    if (job.action === "test-printers") {
      const results = await testPrinters(job.account, job.printers, signal);
      update = { ...view, checks: new Map([...(view.checks ?? []), ...results]) };
    } else {
      update = { discovery: await changeAccount(job, signal) };
    }
  } catch (error) {
    signal.throwIfAborted();
    return failedChange(error, job, view, signal);
  }
  // A successful test or discovery belongs only to the original profile and revision.
  signal.throwIfAborted();
  return refreshed(await readAccounts(signal), job, update);
}

export function usePrusa(destination: Destination, callback?: PrusaReturn) {
  const [{ view, job, retry }, setState] = useState<State>(() => ({
    view: {},
    job: { action: "load", callback: callback ?? signInReturn(destination) },
  }));

  useEffect(() => {
    if (!job) return;
    const controller = new AbortController();
    const { signal } = controller;
    void run(job, view, destination, signal).then(
      (next) => {
        if (signal.aborted) return;
        const account = job.action === "load" ? next.panel?.account : undefined;
        setState({ view: next, job: account && { action: "printers", account } });
      },
      (error) => {
        if (signal.aborted) return;
        const failed = loadFailure(error);
        setState({ view: failed, retry: job.action === "load" && !failed.guest ? job : undefined });
      },
    );
    return () => controller.abort();
  }, [job, view, destination]);

  function show(panel?: Panel) {
    setState({ view: { accounts: view.accounts, panel } });
  }

  function start(task: Job) {
    if (task.action === "load") {
      setState({ view: {}, job: retry ?? task });
      return;
    }
    if (task.action === "test-printers" || task.action === "enroll") {
      setState({ view: { ...view, error: undefined }, job: task });
      return;
    }
    const panel = task.action === "printers" ? { mode: "manage" as const, account: task.account } : view.panel;
    setState({ view: { accounts: view.accounts, panel }, job: task });
  }

  function review() {
    const { accounts, panel, discovery, checks } = view;
    if (!discovery) return;
    const printers = discovery.printers.map((printer) =>
      checks?.get(printer)?.status === "already_added" ? { ...printer, already_added: true } : printer,
    );
    setState({ view: { accounts, panel, discovery: { ...discovery, printers }, reviewing: true } });
  }

  return { ...view, destination, busy: job?.action, show, start, review };
}

export type Prusa = ReturnType<typeof usePrusa>;
