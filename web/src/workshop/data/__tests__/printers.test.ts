import { describe, expect, test } from "bun:test";
import { printer } from "../../__tests__/fixtures";
import {
  fleetCounts,
  formatLeft,
  idle,
  jobTitle,
  progressPercent,
  reach,
  secondsLeft,
  slotLabel,
  visiblePrinters,
} from "../printers";
import { enclosureReadings, toolheadReadings } from "../readings";

describe("printer reach", () => {
  test("counts printing, idle, and offline machines, and paused, failed, and finished ones as needing attention", () => {
    const counts = fleetCounts([
      printer({ job_state: "printing", job_name: "bracket.gcode", job_progress: 0.64 }),
      printer({ id: "2", name: "Bench" }),
      printer({ id: "3", name: "Shelf", status: "unavailable" }),
      printer({ id: "4", job_state: "paused" }),
      printer({ id: "5", job_state: "error" }),
      printer({ id: "6", job_state: "complete" }),
    ]);
    expect(counts).toEqual({ printing: 1, attention: 3, idle: 1, offline: 1 });
  });

  test("a stopped job is Stopped, not Failed, and an ended job whose plate is cleared is Idle", () => {
    expect(reach(printer({ job_state: "cancelled" }))).toBe("stopped");
    expect(reach(printer({ job_state: "error" }))).toBe("failed");
    expect(reach(printer({ job_state: "complete" }))).toBe("finished");
    for (const job_state of ["complete", "cancelled", "error"]) {
      expect(reach(printer({ job_state, plate_cleared: true }))).toBe("idle");
    }
    const counts = fleetCounts([
      printer({ job_state: "cancelled" }),
      printer({ id: "2", job_state: "complete", plate_cleared: true }),
    ]);
    expect(counts).toEqual({ printing: 0, attention: 1, idle: 1, offline: 0 });
  });

  test("judges idleness by the last job state, as the service does, even when offline", () => {
    expect(idle(printer({ job_state: "standby" }))).toBe(true);
    expect(idle(printer({ status: "unavailable", job_state: "printing" }))).toBe(false);
    expect(idle(printer({ status: "unavailable", job_state: "paused" }))).toBe(false);
    expect(idle(printer({ job_state: null }))).toBe(false);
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

describe("printer readings", () => {
  test("estimates the time left from the time printed and the progress", () => {
    const running = printer({ job_state: "printing", job_progress: 0.25, print_duration: 1200 });
    expect(secondsLeft(running)).toBe(3600);
    expect(formatLeft(3600)).toBe("1 h left");
    expect(formatLeft(4320)).toBe("1 h 12 m left");
    expect(formatLeft(20)).toBe("1 m left");
    expect(secondsLeft(printer({ job_state: "printing", job_progress: 0.001, print_duration: 5 }))).toBeNull();
    expect(secondsLeft(printer({ job_progress: 0.5, print_duration: 600 }))).toBeNull();
    const estimated = printer({
      job_state: "printing",
      job_progress: 0.25,
      print_duration: 1200,
      remaining_seconds: 2220,
    });
    expect(secondsLeft(estimated)).toBe(2220);
  });

  test("shows every toolhead on a toolchanger and a single one as the nozzle", () => {
    const toolheads = ["T1", "T2", "T3", "T4"].map((label, index) => ({
      label,
      temperature: 20 + index,
      target: 0,
      active: index === 2,
    }));
    const four = toolheadReadings(printer({ toolheads }));
    expect(four.map((reading) => reading.label)).toEqual(["T1", "T2", "T3", "T4"]);
    expect(four.filter((reading) => reading.active).map((reading) => reading.label)).toEqual(["T3"]);
    const one = toolheadReadings(printer({ toolheads: [{ label: "T1", temperature: 200, target: 0, active: false }] }));
    expect(one).toMatchObject([{ label: "Nozzle", value: 200, active: false, several: false }]);
    expect(four.every((reading) => reading.several)).toBe(true);
    expect(toolheadReadings(printer({ nozzle_temp: 190 }))).toEqual([{ label: "Nozzle", value: 190 }]);
  });

  test("shows the chamber only when the printer reports one", () => {
    expect(enclosureReadings(printer({ bed_temp: 60 })).map((reading) => reading.label)).toEqual(["Bed"]);
    expect(enclosureReadings(printer({ bed_temp: 60, chamber_temp: 35 })).map((reading) => reading.label)).toEqual([
      "Bed",
      "Chamber",
    ]);
  });

  test("names a slot by its material, and says when it is empty", () => {
    expect(slotLabel({ index: 1, loaded: true, material: "PLA", color: "#FF8800" })).toBe("PLA");
    expect(slotLabel({ index: 2, loaded: true, material: null, color: null })).toBe("Loaded");
    expect(slotLabel({ index: 3, loaded: false, material: null, color: null })).toBe("Empty");
  });
});
