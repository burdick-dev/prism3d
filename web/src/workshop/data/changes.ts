import type { Printer } from "./printers";
import { keys, refresh, streamIs, workshopClient } from "./query";

/** The workshop's change stream (ADR 0020). */
export const STREAM = "/api/printers/events";

/** The list with `printer` in place of the one with its id, or added in name order. */
export function withPrinter(list: Printer[], printer: Printer): Printer[] {
  if (list.some((known) => known.id === printer.id)) {
    return list.map((known) => (known.id === printer.id ? printer : known));
  }
  return [...list, printer].sort((a, b) => a.name.localeCompare(b.name));
}

const readAgain = () => refresh([]);

type Change = (list: Printer[]) => Printer[];

/** How many list reads have started, and when each one still on its way started. */
let started = 0;
const reading = new Set<number>();
/** The changes heard while a read was on its way, each with how many reads had started by then. */
let heard: { after: number; apply: Change }[] = [];

/**
 * Reads the list with `read`, then applies over the answer each change heard while it was on its
 * way: the answer may have been taken before them. A change heard before the read started is in
 * the answer already. An event does not stop the read, so a busy stream cannot keep the list from
 * being read.
 */
export async function readCurrent(read: () => Promise<Printer[]>): Promise<Printer[]> {
  const mine = ++started;
  reading.add(mine);
  try {
    const list = await read();
    const since = heard.filter((change) => change.after >= mine);
    return since.reduce((current, change) => change.apply(current), list);
  } finally {
    reading.delete(mine);
    // What the oldest read still on its way needs is kept for it.
    const oldest = Math.min(...reading);
    heard = heard.filter((change) => change.after >= oldest);
  }
}

/**
 * Applies a change to the list now, and keeps it for any read on its way, so an older answer
 * cannot put back what it changed, whether that read succeeds or fails. With no list yet, or one
 * whose last read failed, one change cannot make it whole: the list is read, unless a read is on
 * its way already, and that read is never stopped for it.
 */
function change(apply: Change) {
  if (reading.size > 0) heard.push({ after: started, apply });
  const state = workshopClient.getQueryState<Printer[]>(keys.printers);
  if (state?.data && state.status === "success") {
    workshopClient.setQueryData<Printer[]>(keys.printers, apply(state.data));
  } else if (reading.size === 0) {
    void workshopClient.invalidateQueries({ queryKey: keys.printers }, { cancelRefetch: false });
  }
}

function onPrinter(event: Event) {
  const printer = JSON.parse((event as MessageEvent<string>).data) as Printer;
  change((list) => withPrinter(list, printer));
}

function onRemoved(event: Event) {
  const { id } = JSON.parse((event as MessageEvent<string>).data) as { id: string };
  change((list) => list.filter((known) => known.id !== id));
}

function onSampled(event: Event) {
  const { ids } = JSON.parse((event as MessageEvent<string>).data) as { ids: string[] };
  for (const id of ids) void refresh(keys.history(id));
}

/**
 * Opens the change stream and keeps the answers current from it until the returned function closes
 * it. Each time it opens, the first time included, everything is read again: a change could have
 * been missed while it was closed. While it is down, the list and the open graphs read on a timer.
 */
export function startChanges(): () => void {
  if (typeof EventSource === "undefined") return () => undefined;
  const source = new EventSource(STREAM);
  source.addEventListener("open", () => {
    streamIs(true);
    void readAgain();
  });
  source.addEventListener("error", () => {
    streamIs(false);
    // Reading again now starts the timer that keeps the answers current until it reopens.
    void readAgain();
  });
  source.addEventListener("reset", () => void readAgain());
  source.addEventListener("printer", onPrinter);
  source.addEventListener("removed", onRemoved);
  source.addEventListener("sampled", onSampled);
  return () => {
    source.close();
    streamIs(false);
  };
}
