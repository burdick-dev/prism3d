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

/**
 * Applies a change to the list. A read of the list on its way may have been answered before the
 * change, and would put the old list back: it is read again instead, as it is when there is no list
 * to change yet.
 */
function change(apply: (list: Printer[]) => Printer[]) {
  const list = workshopClient.getQueryData<Printer[]>(keys.printers);
  if (!list || workshopClient.isFetching({ queryKey: keys.printers }) > 0) {
    void refresh(keys.printers);
    return;
  }
  workshopClient.setQueryData<Printer[]>(keys.printers, apply(list));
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
