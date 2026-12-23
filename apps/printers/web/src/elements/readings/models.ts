import { type Caption, clockAt, readingCaption } from "../../fleet-data/card-text";
import { type AirDuct, type Fan, nozzleSize } from "../../fleet-data/details";
import { aboutHeater, type PrinterError } from "../../fleet-data/errors";
import type { PersonalPrinter } from "../../fleet-data/fleet-printer";
import {
  chamberRows,
  nozzleRows,
  type PanelReading,
  panelReading,
  panelTitle,
  type Row,
} from "../../fleet-data/panel-text";
import { type Choices, fanChoices, heaterChoices, offOnly } from "../../fleet-data/presets";
import { bambuControls, idle, type Printer, reach } from "../../fleet-data/printers";
import type { PrusaLink } from "../../fleet-data/prusa-links";
import { enclosureReadings, type Reading, toolheadReadings } from "../../fleet-data/readings";
import { notices } from "../../fleet-data/requests";

export type Unit = "°" | "%";
export type Command =
  | { readonly kind: "heater"; readonly id: string; readonly target: number }
  | { readonly kind: "fan"; readonly id: string; readonly target: number }
  | { readonly kind: "duct"; readonly mode: number };

export interface ControlAccess {
  readonly canControl: boolean;
  readonly canEdit: boolean;
}

export interface DuctView {
  readonly duct: AirDuct;
  readonly writable: boolean;
  readonly idle: boolean;
}

export interface Setter {
  readonly name: string;
  readonly kind: "heater" | "fan";
  readonly id: string;
  readonly choices: Choices;
  readonly blocked?: "idleOnly";
}

export interface PanelView {
  readonly printerId: string;
  readonly title: string;
  readonly badge?: string | undefined;
  readonly value: number;
  readonly unit: Unit;
  readonly reading: PanelReading;
  readonly history: { readonly series: string; readonly name: string };
  readonly savedTarget?: boolean;
  readonly message?: PrinterError;
  readonly monitoring?: string;
  readonly canEdit: boolean;
  readonly rows?: readonly Row[];
  readonly duct?: DuctView | undefined;
  readonly setter?: Setter | undefined;
}

interface TileText {
  readonly label: string;
  readonly value: number;
  readonly unit: Unit;
  readonly caption: Caption | null;
  readonly active?: boolean;
  readonly activeDot?: boolean;
  readonly fault?: Pick<PrinterError, "title" | "level"> | undefined;
}

export type TileView = { readonly key: string; readonly text: TileText } & (
  | { readonly kind: "live"; readonly panel: PanelView }
  | { readonly kind: "snapshot" }
  | { readonly kind: "last" }
);

/** The projected values have only JSON data; the fleet records and command functions stay outside. */
export function changed<T>(next: T, previous: T) {
  return JSON.stringify(next) !== JSON.stringify(previous);
}

export function localTemperatures(printer: Printer, link: PrusaLink | undefined, access: ControlAccess): TileView[] {
  const readings = [...toolheadReadings(printer), ...enclosureReadings(printer)];
  if (reach(printer) === "offline") return readings.map((reading) => lastTile(reading, printer.offline_since));
  const tiles = readings.map((reading) => heaterTile(printer, reading, link, access));
  return [...tiles, ...(link?.extra?.missing.map(snapshotTile) ?? [])];
}

export function personalTemperatures(personal: PersonalPrinter, link: PrusaLink | undefined): TileView[] {
  if (!link || link.fresh) return personal.temperatures.map(snapshotTile);
  const { lastCloud, cloud, local } = link;
  return lastCloud == null
    ? localTemperatures(local, undefined, { canControl: false, canEdit: false })
    : cloud.temperatures.map((reading) => lastTile(reading, lastCloud));
}

function temperatureText(reading: Reading, caption: Caption | null): TileText {
  return { label: reading.label, value: Math.round(reading.value), unit: "°", caption };
}

function snapshotTile(reading: Reading): TileView {
  return { key: reading.label, kind: "snapshot", text: temperatureText(reading, readingCaption(reading, true)) };
}

function lastTile(reading: Reading, at: number | null | undefined): TileView {
  const caption = { text: `${Math.round(reading.value)}°${at == null ? "" : ` at ${clockAt(at)}`}` };
  return { key: reading.label, kind: "last", text: temperatureText(reading, caption) };
}

function heaterTile(printer: Printer, reading: Reading, link: PrusaLink | undefined, access: ControlAccess): TileView {
  const { heater, label } = reading;
  const settable = heater && printer.settable?.includes(heater) ? heater : undefined;
  const message = heater ? printer.errors?.find(aboutHeater(heater)) : undefined;
  const savedTarget = link?.extra?.targets.get(label);
  const target = reading.target ?? savedTarget;
  const caption =
    link && target == null && (label === "Bed" || label === "Nozzle")
      ? { text: "target not reported" }
      : readingCaption({ ...reading, target }, Boolean(settable) || target != null);
  return {
    key: label,
    kind: "live",
    text: {
      ...temperatureText(reading, caption),
      active: reading.active === true,
      activeDot: reading.active === true && reading.several === true,
      fault: message && { title: message.title, level: message.level },
    },
    panel: heaterPanel(printer, reading, access, { settable, message, savedTarget }),
  };
}

interface HeaterSupport {
  readonly settable: string | undefined;
  readonly message: PrinterError | undefined;
  readonly savedTarget: number | undefined;
}

function heaterPanel(printer: Printer, reading: Reading, access: ControlAccess, support: HeaterSupport): PanelView {
  const { settable, message, savedTarget } = support;
  const chamber = reading.heater === "chamber" || reading.label === "Chamber";
  const heated = Boolean(settable);
  const monitoring = bambuControls(printer) === "monitoring_only";
  return {
    printerId: printer.id,
    title: panelTitle(reading.label),
    badge: activeBadge(reading),
    value: reading.value,
    unit: "°",
    reading: panelReading({ ...reading, target: reading.target ?? savedTarget }, heated),
    history: {
      series: reading.heater ?? reading.label.toLowerCase(),
      name: chamber ? "Chamber" : reading.heater === "bed" ? "Bed" : "Nozzle",
    },
    savedTarget: savedTarget != null,
    ...(message ? { message } : {}),
    ...(monitoring
      ? { monitoring: "Temperature can’t be set from Prism3D while this printer is monitoring only." }
      : {}),
    canEdit: monitoring && access.canEdit,
    rows: chamber ? chamberRows(printer, heated) : nozzleRows(printer, reading.heater ?? reading.label, reading.nozzle),
    duct: chamber ? ductView(printer, access) : undefined,
    setter:
      settable && access.canControl && !monitoring ? heaterSetter(printer, reading, settable, !!message) : undefined,
  };
}

function activeBadge({ several, active, activeKnown }: Reading) {
  return several && active && activeKnown !== false ? "Active" : undefined;
}

function heaterSetter(printer: Printer, reading: Reading, id: string, faulted: boolean): Setter {
  const choices = heaterChoices(printer, id, reading.target);
  return {
    name: "Set temperature",
    kind: "heater",
    id,
    choices: faulted ? offOnly(choices, notices.heaterFault) : choices,
    ...(idle(printer) ? {} : { blocked: "idleOnly" }),
  };
}

export function fanTile(printer: Printer, fan: Fan, access: ControlAccess): TileView {
  const title = `${fan.label} fan`;
  const monitoring = bambuControls(printer) === "monitoring_only";
  return {
    key: JSON.stringify([fan.label, fan.id]),
    kind: "live",
    text: { label: fan.label, value: Math.round(fan.percent), unit: "%", caption: fan.id ? null : { text: "auto" } },
    panel: {
      printerId: printer.id,
      title,
      value: fan.percent,
      unit: "%",
      reading: { target: null, caption: fan.id ? (idle(printer) ? null : "Auto · set by the print") : "Auto" },
      history: { series: `fan:${fan.label}`, name: title },
      ...(monitoring
        ? { monitoring: "Fan speed can’t be set from Prism3D while this printer is monitoring only." }
        : {}),
      canEdit: monitoring && access.canEdit,
      setter:
        fan.id && access.canControl && !monitoring
          ? { name: "Set speed", kind: "fan", id: fan.id, choices: fanChoices(fan.percent) }
          : undefined,
    },
  };
}

export function ductView(printer: Printer, access: ControlAccess): DuctView | undefined {
  const monitoring = bambuControls(printer) === "monitoring_only";
  const { air_duct: duct } = printer.details ?? {};
  if (duct && (access.canControl || monitoring)) return { duct, idle: idle(printer), writable: !monitoring };
  return undefined;
}

export function u1NozzleSizes(printer: Printer) {
  if (printer.model.id !== "snapmaker-u1") return [];
  const sizes = ["T1", "T2", "T3", "T4"].map((label) => {
    const diameter = printer.toolheads?.find((head) => head.label === label)?.nozzle?.diameter;
    return { label, size: diameter != null && diameter > 0 ? `${nozzleSize(diameter)} mm` : null };
  });
  return sizes.some(({ size }) => size != null) ? sizes : [];
}
