import type { DataOwner, Resource, ResourceUpdate } from "@prism3d/shared/runtime";
import type { Printer, PrinterModel } from "./printers";
import { eventValue, isPrinter, isPrinterModel, record, text } from "./wire";

export const printersOwner: DataOwner = {
  id: "printers",
  changes: {
    path: "events",
    events: {
      sampled: (event) => {
        const value = eventValue(event);
        const ids = record(value) ? value["ids"] : undefined;
        return Array.isArray(ids) ? ids.filter(text).map((id) => ["history", id]) : [];
      },
    },
  },
};

export class FleetReadError extends Error {
  constructor(readonly status: number) {
    super("The printer list could not be read.");
  }
}

function changed(event: MessageEvent<unknown>): ResourceUpdate<Printer[]> | undefined {
  const printer = eventValue(event);
  if (!isPrinter(printer)) return undefined;
  return {
    key: printer.id,
    apply: (list) =>
      list.some(({ id }) => id === printer.id)
        ? list.map((known) => (known.id === printer.id ? printer : known))
        : [...list, printer].sort((a, b) => a.name.localeCompare(b.name)),
  };
}

function removed(event: MessageEvent<unknown>): ResourceUpdate<Printer[]> | undefined {
  const value = eventValue(event);
  if (!record(value)) return undefined;
  const { id } = value;
  return text(id) && id ? { key: id, apply: (list) => list.filter((known) => known.id !== id) } : undefined;
}

/** Every card and Settings' overlay builder share the authoritative fleet answer. */
export const printersResource: Resource<Printer[]> = {
  owner: printersOwner,
  key: ["printers"],
  staleTime: Infinity,
  pollWhileDisconnected: 2_000,
  updates: { printer: changed, removed },
  async read({ request }) {
    const response = await request("");
    if (!response.ok) throw new FleetReadError(response.status);
    const rows: unknown = await response.json();
    if (!Array.isArray(rows) || !rows.every(isPrinter)) throw new FleetReadError(response.status);
    return rows;
  },
};

export const modelsResource: Resource<PrinterModel[]> = {
  owner: { id: "host" },
  key: ["printer-models"],
  staleTime: Infinity,
  async read({ request }) {
    const response = await request("printer-models");
    if (!response.ok) throw new Error("Could not load printer models");
    const rows: unknown = await response.json();
    if (!Array.isArray(rows) || !rows.every(isPrinterModel)) throw new Error("Could not load printer models");
    return rows;
  },
};
