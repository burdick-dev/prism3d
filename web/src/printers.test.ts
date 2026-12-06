import { describe, expect, test } from "bun:test";
import { fleetCounts, jobTitle, progressPercent, reach, visiblePrinters, type Printer } from "./printers";

function printer(overrides: Partial<Printer> = {}): Printer {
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
    ...overrides,
  };
}

describe("printer reach", () => {
  test("counts a printing machine separately from an idle one and an offline one", () => {
    const counts = fleetCounts([
      printer({ job_state: "printing", job_name: "bracket.gcode", job_progress: 0.64 }),
      printer({ id: "2", name: "Bench" }),
      printer({ id: "3", name: "Shelf", status: "unavailable" }),
    ]);
    expect(counts).toEqual({ printing: 1, idle: 1, offline: 1 });
  });

  test("hides an offline printer and matches the search by name", () => {
    const printers = [
      printer({ name: "U1", job_state: "printing" }),
      printer({ id: "2", name: "Bench", status: "unavailable" }),
    ];
    expect(visiblePrinters(printers, "ben", false).map((item) => item.name)).toEqual(["Bench"]);
    expect(visiblePrinters(printers, "", true).map((item) => item.name)).toEqual(["U1"]);
  });

  test("does not invent a job or a progress for a printer that is not reporting", () => {
    const offline = printer({ status: "unavailable", job_name: "old.gcode", job_progress: 0.2 });
    expect(reach(offline)).toBe("offline");
    expect(jobTitle(offline)).toBe("Not reporting");
    expect(progressPercent(offline)).toBeNull();
    expect(jobTitle(printer())).toBe("No active job");
    expect(progressPercent(printer({ job_state: "printing", job_progress: 0.64 }))).toBe(64);
  });
});
