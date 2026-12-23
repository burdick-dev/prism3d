import type { Unit } from "../../fleet-data/details";
import { aboutSlot, aboutUnit, type PrinterError, ranOutSlot } from "../../fleet-data/errors";
import type { Printer, Slot } from "../../fleet-data/printers";
import { type HeldSpool, inventoryFor, type SlotUnit } from "./slot-inventory";

export type Tile = {
  id: string;
  slot: Slot;
  unit: SlotUnit;
  message: PrinterError | null;
  kind: "sensor" | "runout" | "holder" | "assumed-holder";
  inventory: ReturnType<typeof inventoryFor> | undefined;
};
type UnitTiles = { unit: Unit; message: PrinterError | null; tiles: Tile[] };
type Layout =
  | { kind: "none" }
  | { kind: "standalone"; tiles: Tile[] }
  | { kind: "report"; tiles: Tile[]; groups: UnitTiles[]; external: Tile[] };

function manualHolder(slot: Slot) {
  return Boolean(slot.external && slot.unreported && slot.holder && !slot.loaded && !slot.tag);
}

const defaultHolder: Slot = {
  index: 1,
  external: true,
  holder: "external",
  unreported: true,
  loaded: false,
  material: null,
  color: null,
};

/** A linked cloud view can show inventory but not stale local sensor readings. */
export function filamentLayout(printer: Printer, manualOnly: boolean): Layout {
  const slots = printer.slots ?? [];
  const units = printer.details?.units ?? [];
  const [first] = slots;
  const tile = toTile(printer);
  if (!units.length && (!first || (slots.length === 1 && manualHolder(first)))) {
    return { kind: "standalone", tiles: [tile(first ?? defaultHolder, {}, first ? "holder" : "assumed-holder")] };
  }
  if (!slots.length || manualOnly) return { kind: "none" };
  return {
    kind: "report",
    tiles: slots.filter((slot) => !slot.external && slot.unit == null).map((slot) => tile(slot, {})),
    groups: units.map((unit, index) => ({
      unit,
      message: printer.errors?.find(aboutUnit(index)) ?? null,
      tiles: slots.filter((slot) => slot.unit === index).map((slot) => tile(slot, unit)),
    })),
    external: slots.filter((slot) => slot.external).map((slot) => tile(slot, {})),
  };
}

function toTile(printer: Printer) {
  const ranOut = ranOutSlot(printer);
  return (slot: Slot, unit: SlotUnit, kind = tileKind(slot, ranOut)): Tile => {
    const inventory =
      kind === "runout" || (kind === "sensor" && !slot.loaded) ? undefined : inventoryFor(slot, printer.id, unit);
    return {
      id: JSON.stringify([printer.id, kind, slot.unit, slot.external, slot.index, inventory?.key]),
      slot,
      unit,
      message:
        slot.external || slot.unit == null ? null : (printer.errors?.find(aboutSlot(slot.unit, slot.index)) ?? null),
      kind,
      inventory,
    };
  };
}

function tileKind(slot: Slot, ranOut: Slot | null): Tile["kind"] {
  return !slot.external && slot === ranOut ? "runout" : manualHolder(slot) ? "holder" : "sensor";
}

export function allTiles(layout: Layout): readonly Tile[] {
  if (layout.kind === "none") return [];
  if (layout.kind === "standalone") return layout.tiles;
  return [...layout.tiles, ...layout.groups.flatMap(({ tiles }) => tiles), ...layout.external];
}

/** Inventory weight isn't printer telemetry or an RFID tag. */
export function reportedHolder(holder: Slot, spool: HeldSpool | null): Slot {
  return {
    ...defaultHolder,
    index: holder.index,
    holder: holder.holder,
    loaded: spool !== null,
    material: spool?.material ?? null,
    color: spool?.hex ?? null,
    filament: spool
      ? { color_name: spool.color, name: null, id: null, nozzle_min: null, nozzle_max: null, k: null }
      : undefined,
  };
}
