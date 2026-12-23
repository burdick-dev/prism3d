import { noDetails } from "../details";
import type { Printer } from "../printers";

export function printerFixture(overrides: Partial<Printer> = {}): Printer {
  return {
    id: "atlas",
    name: "Atlas",
    address: "fixture.test",
    model: { id: "fixture-moonraker", name: "XL", description: "", protocol: "moonraker", drawing: "single" },
    status: "connected",
    job_state: "standby",
    job_name: null,
    job_progress: null,
    print_duration: null,
    remaining_seconds: null,
    nozzle_temp: null,
    bed_temp: null,
    chamber_temp: null,
    toolheads: [],
    slots: null,
    camera: null,
    light_on: null,
    has_token: false,
    details: noDetails,
    ...overrides,
  };
}
