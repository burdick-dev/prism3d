import { materialName } from "../../material";
import { slotPlace } from "./panel-text";
import type { Printer, Reach, Slot } from "./printers";
import { enclosureReadings, toolheadReadings } from "./readings";

/** What the print needs, from least to most (#89). */
export type Level = "info" | "check" | "act" | "stop";

/**
 * The part of the card a message is about, where it shows (ADR 0012): the error
 * panel, a filament slot or unit, a heater's tile, the camera, the door chip, or the notices list.
 */
export type Place = "job" | "slot" | "unit" | "heater" | "camera" | "door" | "printer";

/** An error the printer reports, in Prism3D's words, with its level settled by the service. */
export type PrinterError = {
  /** Prism3D's message id, such as `filament.ran_out`. */
  message: string;
  category: string;
  level: Level;
  place: Place;
  title: string;
  detail: string;
  /** The printer's own code, as its maker writes it. */
  code?: string;
  /** The maker's troubleshooting page or code reference. */
  link?: string | undefined;
  /** If present, use this title for the link and show the raw code separately. */
  link_label?: string | undefined;
  /** The printer's own words, from a printer that gives text rather than a code. */
  said?: string;
  /** The slot it is about, such as the one that ran out: its unit by place, and its number from 1. */
  slot?: { unit: number; index: number } | undefined;
  /** The filament unit it is about, by its place in the card's list. */
  unit?: number;
  /** The heater it is about: a toolhead's label, `bed`, or `chamber`. */
  heater?: string;
};

/** The message for filament that ran out, and for a door open during a job. */
export const RAN_OUT = "filament.ran_out";
export const DOOR_OPEN = "enclosure.door_open";

export const levelLabel: Record<Level, string> = { info: "Info", check: "Check", act: "Act", stop: "Stop" };

/**
 * The error the card's panel shows (Figma, Event workflows): the most serious about the job, or the
 * door once a pause raises it, when it is Stop or Act and the job is running or still on the plate. An idle or offline printer shows none.
 */
export function panelError(printer: Printer, state: Reach): PrinterError | null {
  if (state === "idle" || state === "offline") return null;
  const first = printer.errors?.find(
    (error) => error.place === "job" || (error.place === "door" && error.level !== "check"),
  );
  return first && (first.level === "stop" || first.level === "act") ? first : null;
}

/** Whether any message, about whatever part, is Stop or Act, so a printing printer needs a person. */
export function needsPerson(printer: Printer) {
  return printer.errors?.some((error) => error.level === "stop" || error.level === "act") ?? false;
}

/** The slot a runout names, as the filament list has it. */
export function ranOutSlot(printer: Printer): Slot | null {
  const place = printer.errors?.find((error) => error.message === RAN_OUT)?.slot;
  if (!place) return null;
  return (
    printer.slots?.find((slot) => !slot.external && slot.unit === place.unit && slot.index === place.index) ?? null
  );
}

/**
 * What the panel says to do. A runout first names the slot and the filament it held, as in "AMS 1 ·
 * slot 2 · PETG Blue. Load the same filament, then resume."
 */
export function errorDetail(printer: Printer, error: PrinterError) {
  const slot = error.message === RAN_OUT ? ranOutSlot(printer) : null;
  if (!slot) return error.detail;
  const material = slot.material ? materialName(slot.material) : null;
  const filament = [material, slot.filament?.color_name].filter(Boolean).join(" ");
  return `${[slotPlace(printer, slot), filament].filter(Boolean).join(" · ")}. ${error.detail}`;
}

/** Whether the printer raises its open door as an error, which it does only during a job. */
export function doorRaised(printer: Printer) {
  return printer.errors?.some((error) => error.message === DOOR_OPEN) ?? false;
}

/** The most serious message about one part of the card, such as one slot or one heater. */
export function messageAbout(printer: Printer, about: (error: PrinterError) => boolean): PrinterError | null {
  return printer.errors?.find(about) ?? null;
}

export const aboutSlot = (unit: number, index: number) => (error: PrinterError) =>
  error.place === "slot" && error.slot?.unit === unit && error.slot.index === index;
export const aboutUnit = (unit: number) => (error: PrinterError) => error.place === "unit" && error.unit === unit;
export const aboutHeater = (heater: string) => (error: PrinterError) =>
  error.place === "heater" && error.heater === heater;
export const aboutCamera = (error: PrinterError) => error.place === "camera";

const detailPlaces: readonly Place[] = ["slot", "unit", "heater"];

/**
 * The messages about the whole printer, for the notices list, most serious first. One about a
 * slot, unit, heater, or camera the card doesn't show is listed here too, including in Compact.
 */
export function printerMessages(printer: Printer, detailsHidden = false): PrinterError[] {
  return (
    printer.errors?.filter(
      (error) =>
        (detailsHidden && detailPlaces.includes(error.place)) || error.place === "printer" || !onCard(printer, error),
    ) ?? []
  );
}

/**
 * Whether the card shows the part a slot, unit, heater, or camera message is about. An empty slot
 * has no details to open, so its message is listed in notices too.
 */
function onCard(printer: Printer, error: PrinterError) {
  const slots = (printer.slots ?? []).filter((slot) => !slot.external);
  switch (error.place) {
    case "slot": {
      const place = error.slot;
      return !!place && slots.some((slot) => slot.loaded && aboutSlotPlace(place)(slot));
    }
    case "unit":
      return slots.length > 0 && error.unit != null && error.unit < (printer.details?.units.length ?? 0);
    case "heater":
      return [...toolheadReadings(printer), ...enclosureReadings(printer)].some((each) => each.heater === error.heater);
    case "camera":
      return !!printer.camera;
    default:
      return true;
  }
}

const aboutSlotPlace = (place: { unit: number; index: number }) => (slot: Slot) =>
  slot.unit === place.unit && slot.index === place.index;
