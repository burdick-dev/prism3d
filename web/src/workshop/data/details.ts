/** More of what a printer reports, for the card's detail. A part is empty when it is not reported. */
export type Details = {
  firmware_version?: string;
  /** A setting on the printer, never evidence of a cloud session. */
  configured_mode?: "cloud" | "lan";
  layer: number | null;
  total_layers: number | null;
  plate: number | null;
  bed_target?: number | null;
  fans: Fan[];
  /** Nozzles apart from the heaters, such as a Bambu nozzle rack. */
  nozzles: Nozzle[];
  /** Filament units, such as Bambu AMS units. */
  units: Unit[];
  door_open: boolean | null;
  wifi_dbm: number | null;
  /** A Bambu H2 or H3 printer's air duct; absent on printers without one. */
  air_duct?: AirDuct | null | undefined;
  /** What the jog controls need, on a printer Prism3D can jog and home. */
  motion?: Motion | null;
  /** The step the printer is on before its first layer, such as "Auto bed levelling". */
  preparing?: string | null;
  /** Which of the planned preparation steps that is, and how many there are: [2, 4] for "Step 2 of 4". */
  preparing_step?: [number, number] | null;
};

/** A fan; `id` is what Prism3D sets it by, absent for a fan the firmware runs itself. */
export type Fan = { label: string; percent: number; id?: string };

/** The air duct's mode, 0 cooling or 1 heating, and the modes a person may switch to. */
export type AirDuct = { mode: number; modes: number[] };

/** Where the toolhead may move, as the printer reports it. */
export type Motion = {
  /** The axes homed, of "x", "y", and "z". */
  homed: string;
  /** Whether the active nozzle is hot enough to extrude. */
  can_extrude: boolean;
  /** The nozzle temperature extruding needs, when known. */
  extrude_from?: number | null;
  /** The step sizes, in millimeters, the printer takes for one move. */
  steps: number[];
};
export type Nozzle = {
  label: string;
  diameter: number | null;
  color: string | null;
  active: boolean;
  /** `in_use`, `mounted`, or `docked`, when the printer says. */
  status?: string;
  info?: NozzleInfo;
};

/** What a printer says about one nozzle. A part it does not report is `null`. */
export type NozzleInfo = {
  diameter: number | null;
  material: string | null;
  flow: string | null;
  /** Percent of expected life; above 100 means past it. */
  wear: number | null;
  max_temp: number | null;
  serial: string | null;
  filament: string | null;
  filament_id: string | null;
  filament_color: string | null;
};
/** A filament unit; `id` is the printer's own number for it, when it reports one. */
export type Unit = { name: string; humidity: number | null; temperature: number | null; id?: number | undefined };

export const noDetails: Details = {
  layer: null,
  total_layers: null,
  plate: null,
  fans: [],
  nozzles: [],
  units: [],
  door_open: null,
  wifi_dbm: null,
};

/** "Plate 10 · layer 212 of 212", or whichever part the printer reports. */
export function plateAndLayer(details: Details) {
  const parts: string[] = [];
  if (details.plate != null) parts.push(`Plate ${details.plate}`);
  if (details.layer != null && details.total_layers != null) {
    parts.push(`layer ${details.layer} of ${details.total_layers}`);
  }
  const line = parts.join(" · ");
  return line ? line.charAt(0).toUpperCase() + line.slice(1) : null;
}

export type PassiveFact = {
  text: string;
  label: string;
  warn?: boolean;
} & ({ kind: "wifi" } | { kind: "door"; open: boolean });

/** A compact card shows just the number of notices. */
export type NoticesFact = { kind: "notices"; text: string; short: string; label: string };

/**
 * The facts row: signal and door, each only when reported, and the count of the printer's
 * messages while there are any (ADR 0012). `doorRaised` marks the door.
 */
export function facts(details: Details, doorRaised = false, notices = 0): (PassiveFact | NoticesFact)[] {
  const list: (PassiveFact | NoticesFact)[] = [];
  if (details.wifi_dbm != null) {
    const text = `${details.wifi_dbm.toString().replace("-", "−")} dBm`;
    list.push({ kind: "wifi", text, label: `Wi-Fi signal ${text}` });
  }
  if (details.door_open != null) list.push(doorFact(details.door_open, doorRaised));
  if (notices > 0) {
    const text = notices === 1 ? "1 notice" : `${notices} notices`;
    list.push({ kind: "notices", text, short: String(notices), label: `${text} from the printer` });
  }
  return list;
}

function doorFact(open: boolean, doorRaised: boolean): PassiveFact {
  if (!open) return { kind: "door", open, label: "Door closed", text: "Closed" };
  const label = "Door open";
  return { kind: "door", open, label, text: doorRaised ? label : "Open", warn: doorRaised };
}

/** `0.4`, not `0.40`; nothing when the size is unknown. */
export function nozzleSize(diameter: number | null) {
  return diameter == null ? "—" : String(Number(diameter.toFixed(2)));
}
