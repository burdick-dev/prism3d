import type { History } from "../data/history";
import type { Printer, PrinterModel } from "../data/printers";

export const u1Model: PrinterModel = {
  id: "snapmaker-u1",
  name: "Snapmaker U1",
  description: "Enclosed four-toolhead",
  protocol: "moonraker",
  drawing: "toolchanger",
};

export const genericModel: PrinterModel = {
  id: "other-moonraker",
  name: "Other Moonraker printer",
  description: "Moonraker printer",
  protocol: "moonraker",
  drawing: "single",
};

export const coreOneModel: PrinterModel = {
  id: "prusa-core-one",
  name: "Prusa CORE One",
  description: "Enclosed CoreXY",
  protocol: "prusalink",
  drawing: "enclosed",
};

export function printer(overrides: Partial<Printer> = {}): Printer {
  return {
    id: "1",
    name: "U1",
    address: "http://127.0.0.1:7125",
    status: "connected",
    job_state: "standby",
    job_name: "",
    job_progress: 0,
    nozzle_temp: null,
    bed_temp: null,
    model: u1Model,
    toolheads: [],
    chamber_temp: null,
    print_duration: null,
    remaining_seconds: null,
    slots: null,
    light_on: null,
    has_token: false,
    ...overrides,
  };
}

export const x1cModel: PrinterModel = {
  id: "bambu-x1c",
  name: "Bambu Lab X1 Carbon",
  description: "Enclosed CoreXY",
  protocol: "bambu",
  drawing: "enclosed",
};

/** The bed over a print's first five minutes: heating to 60°, with the service started before it. */
export function history(overrides: Partial<History> = {}): History {
  const from = 1_700_000_000;
  return {
    started: from - 3600,
    from,
    to: from + 300,
    job_started: from,
    points: [
      { at: from, value: 25, target: 60 },
      { at: from + 100, value: 45, target: 60 },
      { at: from + 200, value: 59.6, target: 60 },
      { at: from + 300, value: 60.1, target: 60 },
    ],
    stats: { now: 60.1, avg: 47.4, min: 25, max: 60.1 },
    ...overrides,
  };
}
