import { type FleetStatus, fleetStatus, type Printer, secondsLeft } from "./printers";

export type StatusFilter = "all" | FleetStatus;
export type GroupBy = "none" | "model" | "brand" | "location";
export type PrintOrder = "soonest" | "latest" | "shortest" | "longest";

type GroupChoice = { key: string; label: string };

export type FleetView = {
  status: StatusFilter;
  hideOffline: boolean;
  query: string;
  groupBy: GroupBy;
  only: GroupChoice | null;
  printOrder: PrintOrder;
};

export const initialFleetView: FleetView = {
  status: "all",
  hideOffline: false,
  query: "",
  groupBy: "none",
  only: null,
  printOrder: "soonest",
};

type Group = GroupChoice & { missing?: boolean };
type Bucket = Group & { printers: Printer[] };
const statusRank: Record<FleetStatus, number> = { attention: 0, printing: 1, idle: 2, offline: 3 };
const byName = new Intl.Collator(undefined, { sensitivity: "base" });

function groupOf(printer: Printer, by: Exclude<GroupBy, "none">): Group {
  if (by === "model") return { key: printer.model.id, label: printer.model.name };
  const label = by === "brand" ? printer.model.brand : printer.location;
  if (label) return { key: `named:${label}`, label };
  return { key: "missing", label: by === "brand" ? "Unknown brand" : "No location", missing: true };
}

function buckets(printers: readonly Printer[], by: Exclude<GroupBy, "none">): Bucket[] {
  const grouped = new Map<string, Bucket>();
  for (const printer of printers) {
    const group = groupOf(printer, by);
    let bucket = grouped.get(group.key);
    if (!bucket) {
      bucket = { ...group, printers: [] };
      grouped.set(group.key, bucket);
    }
    bucket.printers.push(printer);
  }
  return [...grouped.values()].sort(
    (a, b) =>
      Number(!!a.missing) - Number(!!b.missing) ||
      byName.compare(a.label, b.label) ||
      (a.key < b.key ? -1 : Number(a.key > b.key)),
  );
}

function compareNames(a: Printer, b: Printer) {
  return byName.compare(a.name, b.name) || a.id.localeCompare(b.id);
}

function knownTime(seconds: number | null): seconds is number {
  return seconds !== null && Number.isFinite(seconds) && seconds >= 0;
}

export function isTotalOrder(order: PrintOrder) {
  return order === "shortest" || order === "longest";
}

export function estimatedPrintTotal(printer: Printer) {
  const remaining = secondsLeft(printer);
  const elapsed = printer.print_duration;
  return knownTime(remaining) && knownTime(elapsed) ? elapsed + remaining : null;
}

function sortTime(printer: Printer, order: PrintOrder) {
  if (isTotalOrder(order)) return estimatedPrintTotal(printer);
  const remaining = secondsLeft(printer);
  return knownTime(remaining) ? remaining : null;
}

function comparePrints(a: Printer, b: Printer, order: PrintOrder) {
  const first = sortTime(a, order);
  const second = sortTime(b, order);
  const direction = order === "latest" || order === "longest" ? -1 : 1;
  if (first === null || second === null) return Number(first === null) - Number(second === null);
  return direction * (first - second);
}

/** Search suspends, rather than replaces, the fleet's current status, group and sort choices. */
export function fleetResults(printers: readonly Printer[], view: FleetView) {
  const needle = view.query.trim().toLowerCase();
  const searching = needle !== "";
  const status = searching ? "all" : view.status;
  const by = searching ? "none" : view.groupBy;
  // A group may become empty after an edit or removal. Keep the restriction until it is cleared.
  const choices = by === "none" ? [] : buckets(printers, by);
  const only = by === "none" ? null : view.only;
  const selected = only && choices.find((group) => group.key === only.key);
  const hideOffline = !searching && status === "all" && view.hideOffline;
  const scope = only ? (selected?.printers ?? []) : printers;
  const shown = scope.filter((printer) => {
    if (searching) {
      return printer.name.toLowerCase().includes(needle) || printer.model.name.toLowerCase().includes(needle);
    }
    const state = fleetStatus(printer);
    return status === "all" ? !(hideOffline && state === "offline") : status === state;
  });
  shown.sort((a, b) => {
    const order =
      status === "printing"
        ? comparePrints(a, b, view.printOrder)
        : statusRank[fleetStatus(a)] - statusRank[fleetStatus(b)];
    return order || compareNames(a, b);
  });
  return { searching, shown, choices, only, groups: by === "none" ? [] : buckets(shown, by) };
}

export type FleetResults = ReturnType<typeof fleetResults>;

export function printerCount(count: number) {
  return `${count} ${count === 1 ? "printer" : "printers"}`;
}
