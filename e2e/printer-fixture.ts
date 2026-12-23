import type { Details } from "../apps/printers/web/src/fleet-data/details";
import type { Printer, PrinterModel } from "../apps/printers/web/src/fleet-data/printers";

export const snapmakerU1: PrinterModel = {
  id: "snapmaker-u1",
  name: "Snapmaker U1",
  brand: "Snapmaker",
  description: "Enclosed four-toolhead",
  protocol: "moonraker",
  drawing: "toolchanger",
};

export const prusaCoreOneL: PrinterModel = {
  id: "prusa-core-one-l",
  name: "Prusa CORE One L",
  brand: "Prusa",
  description: "Large enclosed CoreXY",
  protocol: "prusalink",
  drawing: "enclosed",
};

type PrinterFixture = Pick<Printer, "id" | "name" | "model"> &
  Partial<Omit<Printer, "id" | "name" | "model" | "details">> & { details?: Partial<Details> };

type PrinterView = Printer & { details: Details; finish_photo: string | null };

/** Fill unreported readings the way the Rust printer view serializes them, not as missing keys. */
export function printerFixture({ details, ...printer }: PrinterFixture): PrinterView {
  return {
    address: "http://printer.invalid",
    location: null,
    status: null,
    job_state: null,
    job_name: null,
    job_progress: null,
    nozzle_temp: null,
    bed_temp: null,
    chamber_temp: null,
    print_duration: null,
    remaining_seconds: null,
    toolheads: [],
    slots: null,
    light_on: null,
    has_token: false,
    serial: null,
    errors: [],
    settable: [],
    camera: null,
    job_ended_at: null,
    plate_cleared: false,
    offline_since: null,
    offline_for: null,
    resumed_at: null,
    paused_for: null,
    paused_at: null,
    job_started_at: null,
    door_opened_at: null,
    plate_image: null,
    finish_photo: null,
    ...printer,
    details: {
      layer: null,
      total_layers: null,
      plate: null,
      fans: [],
      nozzles: [],
      units: [],
      door_open: null,
      wifi_dbm: null,
      air_duct: null,
      motion: null,
      preparing: null,
      preparing_step: null,
      ...details,
    },
  };
}
