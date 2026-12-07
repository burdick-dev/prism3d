import { type NozzleInfo, nozzleSize } from "./details";

/** What the nozzle details say, row by row. A value the nozzle lacks is left out. */
export function nozzleRows(nozzle: NozzleInfo | undefined): [string, string][] {
  if (!nozzle) return [];
  const rows: [string, string | null][] = [
    ["Diameter", nozzle.diameter == null ? null : `${nozzleSize(nozzle.diameter)} mm`],
    ["Type", nozzle.material],
    ["Flow", nozzle.flow],
    ["Wear", nozzle.wear == null ? null : `${Math.round(nozzle.wear)}%`],
    ["Max temperature", nozzle.max_temp == null ? null : `${Math.round(nozzle.max_temp)}°`],
    ["Serial", nozzle.serial],
  ];
  return rows.filter((row): row is [string, string] => row[1] != null);
}

/** Whether a nozzle has anything to show, so its tile opens details. */
export function describes(nozzle: NozzleInfo | undefined): nozzle is NozzleInfo {
  return nozzleRows(nozzle).length > 0 || filamentText(nozzle) != null;
}

/** The loaded filament as text: its name, else the printer's filament id, else its colour code. */
export function filamentText(nozzle: NozzleInfo | undefined) {
  return nozzle?.filament ?? nozzle?.filament_id ?? nozzle?.filament_color ?? null;
}

const statuses: Record<string, string> = {
  in_use: "In use",
  mounted: "Mounted",
  docked: "Docked",
  idle: "Idle",
};

/** "In use", "Mounted", "Docked", or "Idle"; nothing for a status the printer did not give. */
export function nozzleStatus(status: string | undefined) {
  return status ? (statuses[status] ?? null) : null;
}

/**
 * A toolhead tile's status: In use or Idle when there are several and the printer says which is
 * active; nothing for the only one, or when which is active is unknown.
 */
export function tileStatus(active: boolean | undefined, several: boolean | undefined, known = true) {
  if (!several || !known) return undefined;
  return active ? "in_use" : "idle";
}

/** What a screen reader hears when the details open: "Left, In use, 0.4 mm, Hardened steel". */
export function nozzleSummary(title: string, status: string | undefined, nozzle: NozzleInfo | undefined) {
  const parts = [
    title,
    nozzleStatus(status),
    ...nozzleRows(nozzle)
      .slice(0, 2)
      .map(([, value]) => value),
  ];
  return parts.filter(Boolean).join(", ");
}
